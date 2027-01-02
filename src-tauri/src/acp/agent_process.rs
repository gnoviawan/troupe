//! ACP agent process transport with whole-tree teardown.
//!
//! [`TreeKillAgent`] is a drop-in replacement for
//! [`agent_client_protocol::AcpAgent`] as the `connect_with` transport. Troupe
//! spawns the agent itself on every platform and mirrors the crate's
//! `ConnectTo` impl: stdin/stdout/stderr debug lines, an error with a stderr
//! tail on a non-zero early exit, and a 1s shutdown grace.
//!
//! On every platform the child's stdio and exit go through tokio's process
//! and I/O types, not async-io or async-process. async-io's readiness
//! registration wakes the waker it replaces whenever `Waker::will_wake` says
//! the new one differs, and the connection runtime polls this transport
//! inside a `FuturesUnordered`, which hands it a fresh waker on every poll.
//! Optimized builds duplicate that waker's vtable, so every poll of an idle
//! agent re-woke itself and the `acp-agent-*` thread pinned a core (#1391 on
//! Unix; on Windows async-process's exit wait did the same). tokio replaces a
//! stored waker without waking it.
//!
//! - **Unix:** teardown SIGKILLs the agent's process group, as the crate does.
//! - **Windows:** the crate kills only the direct child, so agents that spawn
//!   their own workers (Antigravity's `agy_acp_server.exe`, `npx → node`
//!   wrappers) leak one orphan per agent. Here the process is assigned to a
//!   kill-on-close Job Object, and the job is terminated on every exit path:
//!   protocol shutdown, early child exit, connection drop/cancel, and Troupe
//!   exiting (the OS closes the job handle).
//!
//! Job creation failure is logged (`warn`) and the agent runs without
//! tree-kill, exactly as before this transport existed.

use std::collections::VecDeque;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::McpServer;
use agent_client_protocol::{Client, ConnectTo, LineDirection, Role};
use futures::future::Either;

mod bounded_lines;
mod side_process;
pub(crate) use side_process::{SideError, SideProcess};
pub(crate) mod child_env;
mod claude_oneshot;
mod line_filter;
mod spare_null;
mod vendor_link;

type DebugCallback = Arc<dyn Fn(&str, LineDirection) + Send + Sync + 'static>;

/// Apply ACP stdio env entries. When the Codex account gate set
/// [`STRIP_CODEX_API_CREDENTIALS`](crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS),
/// also drop that marker and the two credential names from the child,
/// including values inherited from this process. The Antigravity account gate
/// does the same with
/// [`STRIP_ANTIGRAVITY_API_CREDENTIALS`](crate::acp::antigravity_agent::STRIP_ANTIGRAVITY_API_CREDENTIALS)
/// for `GEMINI_API_KEY` and `GOOGLE_API_KEY`. The host environment is left
/// unchanged.
pub(super) fn apply_stdio_env(
    command: &mut std::process::Command,
    env: &[agent_client_protocol::v1::schema::EnvVariable],
) {
    let marked = |marker: &str| env.iter().any(|var| var.name == marker && var.value == "1");
    let codex_marker = crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS;
    let antigravity_marker = crate::acp::antigravity_agent::STRIP_ANTIGRAVITY_API_CREDENTIALS;
    let strip_codex = marked(codex_marker);
    let strip_antigravity = marked(antigravity_marker);
    // Project env values arrive unexpanded from the renderer (it has no
    // process env): expand `$VAR`/`${VAR}`/`%VAR%` against the host process
    // env, the same expansion the PTY spawn path applies in
    // `merge_environment`, so an ACP agent does not receive a literal `$HOME`.
    // Non-Unicode entries are skipped: they cannot be named by a reference.
    let base: HashMap<String, String> = child_env::expansion_base();
    for env_var in env {
        if child_env::withheld(env, &env_var.name) {
            continue;
        }
        if strip_codex && is_stripped_codex_credential(&env_var.name) {
            continue;
        }
        if strip_antigravity && is_stripped_antigravity_credential(&env_var.name) {
            continue;
        }
        let value = crate::pty::env_expand::expand_env_references(
            &env_var.value,
            &base,
            cfg!(target_os = "windows"),
        );
        command.env(&env_var.name, value);
    }
    if strip_codex {
        command.env_remove(codex_marker);
        command.env_remove("OPENAI_API_KEY");
        command.env_remove("CODEX_ACCESS_TOKEN");
    }
    if strip_antigravity {
        command.env_remove(antigravity_marker);
        for name in crate::acp::antigravity_agent::STRIPPED_CREDENTIALS {
            command.env_remove(name);
        }
    }
    child_env::scrub(command, env);
}

fn is_stripped_codex_credential(name: &str) -> bool {
    name == "OPENAI_API_KEY"
        || name == "CODEX_ACCESS_TOKEN"
        || name == crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS
}

fn is_stripped_antigravity_credential(name: &str) -> bool {
    crate::acp::antigravity_agent::STRIPPED_CREDENTIALS.contains(&name)
        || name == crate::acp::antigravity_agent::STRIP_ANTIGRAVITY_API_CREDENTIALS
}

const STDERR_CAPTURE_LIMIT: usize = 64 * 1024;
const STDERR_READ_BUFFER_SIZE: usize = 8 * 1024;
const STDERR_LINE_TRUNCATION_MARKER: &str = "… [stderr line truncated]";
/// How long an agent may take to exit after its protocol ends before its
/// whole tree is terminated, unless the agent asks for longer with
/// [`TreeKillAgent::with_exit_grace`].
pub(crate) const SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_secs(1);

/// An external ACP agent process whose whole process tree dies with the
/// connection. See the module docs.
pub struct TreeKillAgent {
    server: McpServer,
    debug_callback: Option<DebugCallback>,
    exit_grace: Duration,
    vendor: Option<crate::acp::vendor::Setup>,
    oneshot_auth: Option<Arc<claude_oneshot::OneshotAuth>>,
    filter: Option<line_filter::Filter>,
}

impl TreeKillAgent {
    /// Agent launched from a stdio [`McpServer`] configuration.
    #[must_use]
    pub fn new(server: McpServer) -> Self {
        Self {
            server,
            debug_callback: None,
            exit_grace: SHUTDOWN_GRACE_PERIOD,
            vendor: None,
            oneshot_auth: None,
            filter: None,
        }
    }

    /// Let the agent exit on its own for up to `grace` once the connection
    /// ends (its stdin is closed) before its tree is terminated. The SDK drops
    /// this transport as soon as the client's main closure returns, so a
    /// longer grace hands the running process to a short-lived thread instead
    /// of killing it from `Drop`. Antigravity's PyInstaller launcher removes
    /// its `%TEMP%\_MEI*` unpack folder only when it exits by itself.
    #[must_use]
    pub fn with_exit_grace(mut self, grace: Duration) -> Self {
        self.exit_grace = grace;
        self
    }

    /// Translate the agent's own methods (`acp::vendor`).
    #[must_use]
    pub fn with_vendor(mut self, vendor: Option<crate::acp::vendor::Setup>) -> Self {
        self.vendor = vendor;
        self
    }

    /// Give the isolated Claude sessions of this agent the auth settings of
    /// the user's `settings.json`. They are added after the debug callback.
    #[must_use]
    pub(crate) fn with_claude_oneshot_auth(mut self, on: bool) -> Self {
        self.oneshot_auth = on
            .then(|| claude_oneshot::OneshotAuth::of(&self.server))
            .flatten()
            .map(Arc::new);
        self
    }

    /// Rewrite single lines of the plain connection.
    #[must_use]
    pub(crate) fn with_filter(mut self, filter: Option<crate::acp::vendor::claude::Claude>) -> Self {
        self.filter = filter.map(|f| std::sync::Arc::new(parking_lot::Mutex::new(f)));
        self
    }

    /// Invoke `callback` for every line sent (stdin) or received
    /// (stdout/stderr). Same contract as `AcpAgent::with_debug`.
    #[must_use]
    pub fn with_debug<F>(mut self, callback: F) -> Self
    where
        F: Fn(&str, LineDirection) + Send + Sync + 'static,
    {
        self.debug_callback = Some(Arc::new(callback));
        self
    }
}

impl ConnectTo<Client> for TreeKillAgent {
    async fn connect_to(
        self,
        client: impl ConnectTo<<Client as Role>::Counterpart>,
    ) -> Result<(), agent_client_protocol::Error> {
        if let Some(vendor) = self.vendor {
            return vendor_link::connect(self.server, self.debug_callback, vendor, client).await;
        }
        connect(
            self.server,
            self.debug_callback,
            self.exit_grace,
            self.oneshot_auth,
            self.filter,
            client,
        )
        .await
    }
}

fn internal_error(reason: impl Into<String>) -> agent_client_protocol::Error {
    agent_client_protocol::Error::internal_error().data(reason.into())
}

fn timer(duration: Duration) -> std::pin::Pin<Box<tokio::time::Sleep>> {
    Box::pin(tokio::time::sleep(duration))
}

#[cfg(unix)]
mod process {
    use std::os::unix::process::CommandExt as _;

    use super::internal_error;
    use agent_client_protocol::v1::schema::McpServer;
    use tokio_util::compat::{Compat, TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};

    pub(super) type Stdin = Compat<tokio::process::ChildStdin>;
    pub(super) type Stdout = Compat<tokio::process::ChildStdout>;
    pub(super) type Stderr = Compat<tokio::process::ChildStderr>;

    /// Owns the agent child. Terminating (or dropping) it kills the child's
    /// whole process group; with a `drop_grace`, dropping it first lets the
    /// child exit on its own for that long.
    pub(super) struct TreeGuard {
        child: Option<tokio::process::Child>,
        pub(super) pid: u32,
        pub(super) drop_grace: Option<std::time::Duration>,
    }

    impl TreeGuard {
        pub(super) async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
            match self.child.as_mut() {
                Some(child) => child.wait().await,
                None => Err(std::io::Error::other("agent process already handed off")),
            }
        }

        pub(super) fn terminate(&mut self) {
            // The child leads its own process group, so this reaches the
            // workers of wrapper launchers (`npx → node`, `uvx → python`)
            // and the real agent of a launcher that already exited. `ESRCH`
            // means the group is already gone.
            // SAFETY: `killpg` has no memory-safety preconditions; the pid
            // came from this process's own spawn.
            unsafe { libc::killpg(self.pid as libc::pid_t, libc::SIGKILL) };
            if let Some(child) = self.child.as_mut() {
                drop(child.start_kill());
            }
        }
    }

    impl Drop for TreeGuard {
        fn drop(&mut self) {
            // Without a grace the child stays in `self`, so `terminate` can
            // still kill it directly (no job, or no process group).
            let Some(grace) = self.drop_grace.take() else {
                self.terminate();
                return;
            };
            let Some(mut child) = self.child.take() else {
                self.terminate();
                return;
            };
            let pid = self.pid;
            super::spawn_deferred_teardown(pid, move || {
                let exited =
                    super::wait_for_exit_within(grace, || matches!(child.try_wait(), Ok(Some(_))));
                super::log_deferred_exit(pid, grace, exited);
                // Reach any worker the agent left in its process group.
                // SAFETY: as in `terminate`.
                unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
                drop(child.start_kill());
            });
        }
    }

    pub(super) fn spawn(
        server: &McpServer,
    ) -> Result<(Stdin, Stdout, Stderr, TreeGuard), agent_client_protocol::Error> {
        let McpServer::Stdio(stdio) = server else {
            return Err(internal_error(
                "ACP agents are spawned over stdio; HTTP and SSE transports are not supported",
            ));
        };
        let mut command = std::process::Command::new(&stdio.command);
        command.args(&stdio.args);
        // Scrub AppImage-only vars before applying the agent's own env, so an
        // explicit `env` entry still wins over the cleanup (node/npx agents must
        // resolve host libraries, not the bundled ones — #1435).
        crate::process_util::clean_appimage_env(&mut command);
        super::apply_stdio_env(&mut command, &stdio.env);
        command.process_group(0);
        let mut command = tokio::process::Command::from(command);
        command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(agent_client_protocol::Error::into_internal_error)?;
        let pid = child
            .id()
            .ok_or_else(|| internal_error("agent process exited before it was observed"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| internal_error("Failed to open stdin"))?
            .compat_write();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| internal_error("Failed to open stdout"))?
            .compat();
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| internal_error("Failed to open stderr"))?
            .compat();
        Ok((
            stdin,
            stdout,
            stderr,
            TreeGuard {
                child: Some(child),
                pid,
                drop_grace: None,
            },
        ))
    }
}

#[cfg(windows)]
mod process {
    use super::internal_error;
    use agent_client_protocol::v1::schema::McpServer;
    use tokio_util::compat::{Compat, TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};

    use crate::process_util::KillOnCloseJob;

    pub(super) type Stdin = Compat<tokio::process::ChildStdin>;
    pub(super) type Stdout = Compat<tokio::process::ChildStdout>;
    pub(super) type Stderr = Compat<tokio::process::ChildStderr>;

    /// Owns the agent child and its job. Terminating (or dropping) it kills
    /// the whole tree; with no job it falls back to killing the direct child.
    /// With a `drop_grace`, dropping it first lets the child exit on its own
    /// for that long.
    pub(super) struct TreeGuard {
        child: Option<tokio::process::Child>,
        job: Option<KillOnCloseJob>,
        pub(super) pid: u32,
        pub(super) drop_grace: Option<std::time::Duration>,
    }

    impl TreeGuard {
        pub(super) async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
            match self.child.as_mut() {
                Some(child) => child.wait().await,
                None => Err(std::io::Error::other("agent process already handed off")),
            }
        }

        pub(super) fn terminate(&mut self) {
            if let Some(job) = &self.job {
                if let Err(error) = job.terminate() {
                    log::warn!(
                        "[acp] TerminateJobObject failed; agent descendants may survive: {error}"
                    );
                }
            }
            // Fallback without a job (and a harmless double tap with one).
            if let Some(child) = self.child.as_mut() {
                drop(child.start_kill());
            }
        }
    }

    impl Drop for TreeGuard {
        fn drop(&mut self) {
            // Without a grace the child stays in `self`, so `terminate` can
            // still kill it directly (no job, or no process group).
            let Some(grace) = self.drop_grace.take() else {
                self.terminate();
                return;
            };
            let Some(mut child) = self.child.take() else {
                self.terminate();
                return;
            };
            // The job moves with the child: closing it here would kill the
            // tree (kill-on-close) before the grace ran.
            let job = self.job.take();
            let pid = self.pid;
            super::spawn_deferred_teardown(pid, move || {
                let exited =
                    super::wait_for_exit_within(grace, || matches!(child.try_wait(), Ok(Some(_))));
                super::log_deferred_exit(pid, grace, exited);
                if let Some(job) = &job {
                    if let Err(error) = job.terminate() {
                        log::warn!(
                            "[acp] TerminateJobObject failed; agent descendants may survive: {error}"
                        );
                    }
                }
                drop(child.start_kill());
            });
        }
    }

    pub(super) fn spawn(
        server: &McpServer,
    ) -> Result<(Stdin, Stdout, Stderr, TreeGuard), agent_client_protocol::Error> {
        let McpServer::Stdio(stdio) = server else {
            return Err(internal_error(
                "ACP agents are spawned over stdio; HTTP and SSE transports are not supported",
            ));
        };
        let mut std_cmd = std::process::Command::new(&stdio.command);
        std_cmd.args(&stdio.args);
        super::apply_stdio_env(&mut std_cmd, &stdio.env);
        let mut cmd = tokio::process::Command::from(std_cmd);
        // Same flag the ACP crate sets: no console window for a GUI host.
        cmd.creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(agent_client_protocol::Error::into_internal_error)?;
        let pid = child
            .id()
            .ok_or_else(|| internal_error("agent process exited before it was observed"))?;
        // Assigned immediately after spawn, before the first await, so every
        // exit path (including cancelling the connection) tears the tree down
        // via the guard. A microsecond race remains between spawn and
        // assignment; agents create descendants after ms to seconds, so it
        // is accepted.
        let job = child
            .raw_handle()
            .and_then(|handle| KillOnCloseJob::new_assigned(handle, "ACP agent", true));
        if job.is_some() {
            log::debug!("[acp] agent process {pid} assigned to a kill-on-close job");
        }
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| internal_error("Failed to open stdin"))?
            .compat_write();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| internal_error("Failed to open stdout"))?
            .compat();
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| internal_error("Failed to open stderr"))?
            .compat();
        Ok((
            stdin,
            stdout,
            stderr,
            TreeGuard {
                child: Some(child),
                job,
                pid,
                drop_grace: None,
            },
        ))
    }
}

use process::TreeGuard;

mod deferred_exit;
use deferred_exit::{log_deferred_exit, spawn_deferred_teardown, wait_for_exit_within};

#[derive(Default)]
struct StderrTail {
    bytes: VecDeque<u8>,
    truncated: bool,
}

impl StderrTail {
    fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes.iter().copied());
        let overflow = self.bytes.len().saturating_sub(STDERR_CAPTURE_LIMIT);
        if overflow > 0 {
            self.truncated = true;
            drop(self.bytes.drain(..overflow));
        }
    }

    fn into_string(mut self) -> String {
        let stderr = String::from_utf8_lossy(self.bytes.make_contiguous()).into_owned();
        if self.truncated {
            format!("[stderr truncated; showing last {STDERR_CAPTURE_LIMIT} bytes]\n{stderr}")
        } else {
            stderr
        }
    }
}

/// Splits stderr bytes into bounded lines (`\n` or `\r\n`) for the debug
/// callback.
#[derive(Default)]
struct StderrDebugLines {
    current: Vec<u8>,
    truncated: bool,
}

impl StderrDebugLines {
    fn push(&mut self, bytes: &[u8], callback: &DebugCallback) {
        for &byte in bytes {
            if byte == b'\n' {
                self.emit(callback);
            } else if self.current.len() < STDERR_CAPTURE_LIMIT {
                self.current.push(byte);
            } else {
                self.truncated = true;
            }
        }
    }

    fn finish(&mut self, callback: &DebugCallback) {
        if !self.current.is_empty() || self.truncated {
            self.emit(callback);
        }
    }

    fn emit(&mut self, callback: &DebugCallback) {
        if self.current.last() == Some(&b'\r') {
            self.current.pop();
        }
        let mut line = String::from_utf8_lossy(&self.current).into_owned();
        if self.truncated {
            line.push_str(STDERR_LINE_TRUNCATION_MARKER);
        }
        callback(&line, LineDirection::Stderr);
        self.current.clear();
        self.truncated = false;
    }
}

/// Read stderr to EOF, feeding the debug callback, and return the bounded
/// tail for exit reporting.
async fn drain_stderr(
    mut stderr: impl futures::AsyncRead + Unpin,
    debug_callback: Option<DebugCallback>,
) -> String {
    use futures::AsyncReadExt as _;

    let mut tail = StderrTail::default();
    let mut lines = StderrDebugLines::default();
    let mut buffer = vec![0_u8; STDERR_READ_BUFFER_SIZE];
    loop {
        match stderr.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                tail.push(&buffer[..read]);
                if let Some(callback) = debug_callback.as_ref() {
                    lines.push(&buffer[..read], callback);
                }
            }
            Err(error) => {
                log::warn!("[acp] failed to read agent stderr; no longer capturing: {error}");
                break;
            }
        }
    }
    if let Some(callback) = debug_callback.as_ref() {
        lines.finish(callback);
    }
    tail.into_string()
}

struct ExitedChild {
    guard: TreeGuard,
    status: std::process::ExitStatus,
    stderr_rx: futures::channel::oneshot::Receiver<String>,
}

async fn wait_for_child(
    mut guard: TreeGuard,
    stderr_rx: futures::channel::oneshot::Receiver<String>,
) -> Result<ExitedChild, agent_client_protocol::Error> {
    let status = guard
        .wait()
        .await
        .map_err(|e| internal_error(format!("Failed to wait for process: {e}")))?;
    Ok(ExitedChild {
        guard,
        status,
        stderr_rx,
    })
}

/// Report an observed child exit. Descendants are terminated first: a
/// launcher may exit while a worker it spawned keeps running (and keeps
/// the inherited stderr open).
async fn finish_child_exit(child: ExitedChild) -> Result<(), agent_client_protocol::Error> {
    let ExitedChild {
        mut guard,
        status,
        stderr_rx,
    } = child;
    guard.terminate();
    if status.success() {
        return Ok(());
    }
    let stderr = match futures::future::select(stderr_rx, timer(SHUTDOWN_GRACE_PERIOD)).await {
        Either::Left((stderr, _)) => stderr.unwrap_or_default(),
        Either::Right(_) => {
            log::debug!(
                "[acp] agent stderr stayed open after process exit; reporting status without it"
            );
            String::new()
        }
    };
    let message = if stderr.is_empty() {
        format!("Process exited with {status}")
    } else {
        format!("Process exited with {status}: {stderr}")
    };
    Err(internal_error(message))
}

async fn write_line<W>(writer: &mut W, line: String) -> std::io::Result<()>
where
    W: futures::AsyncWrite + Unpin + ?Sized,
{
    use futures::AsyncWriteExt as _;
    let mut bytes = line.into_bytes();
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}

async fn await_write_during_shutdown<F>(write: F) -> std::io::Result<()>
where
    F: std::future::Future<Output = std::io::Result<()>> + Unpin,
{
    match futures::future::select(write, timer(SHUTDOWN_GRACE_PERIOD)).await {
        Either::Left((result, _)) => result,
        Either::Right(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!(
                "Agent closed its protocol output but pending protocol output did not drain within {SHUTDOWN_GRACE_PERIOD:?}"
            ),
        )),
    }
}

/// Write one protocol line; once the agent closed stdout, a write that
/// does not drain within the grace fails instead of hanging forever.
async fn write_line_with_shutdown_timeout<W>(
    writer: &mut W,
    line: String,
    stdout_eof_rx: &mut Option<futures::channel::oneshot::Receiver<()>>,
    stdout_eof_seen: &mut bool,
) -> std::io::Result<()>
where
    W: futures::AsyncWrite + Unpin + ?Sized,
{
    let write = Box::pin(write_line(writer, line));
    if *stdout_eof_seen {
        return await_write_during_shutdown(write).await;
    }
    let Some(stdout_eof) = stdout_eof_rx.as_mut() else {
        return write.await;
    };
    match futures::future::select(write, stdout_eof).await {
        Either::Left((result, _)) => result,
        Either::Right((stdout_eof, write)) => {
            *stdout_eof_rx = None;
            if stdout_eof.is_err() {
                // Stream dropped (not a clean EOF): no deadline.
                return write.await;
            }
            *stdout_eof_seen = true;
            await_write_during_shutdown(write).await
        }
    }
}

async fn connect(
    server: McpServer,
    debug_callback: Option<DebugCallback>,
    exit_grace: Duration,
    oneshot_auth: Option<Arc<claude_oneshot::OneshotAuth>>,
    filter: Option<line_filter::Filter>,
    client: impl ConnectTo<<Client as Role>::Counterpart>,
) -> Result<(), agent_client_protocol::Error> {
    use futures::io::BufReader;
    use futures::StreamExt as _;

    let (child_stdin, child_stdout, child_stderr, mut guard) = process::spawn(&server)?;
    guard.drop_grace = (exit_grace > SHUTDOWN_GRACE_PERIOD).then_some(exit_grace);
    let pid = guard.pid;

    let (stderr_tx, stderr_rx) = futures::channel::oneshot::channel::<String>();
    let stderr_callback = debug_callback.clone();
    let stderr_future = Box::pin(async move {
        let captured = drain_stderr(child_stderr, stderr_callback).await;
        drop(stderr_tx.send(captured));
    });
    let child_wait = Box::pin(wait_for_child(guard, stderr_rx));

    // Bounded so an agent that never ends a line cannot exhaust memory; an
    // oversized line fails the connection (#1597).
    let stdout_lines = bounded_lines::bounded_lines(
        BufReader::new(child_stdout),
        bounded_lines::MAX_AGENT_STDOUT_LINE_BYTES,
    );
    let incoming_lines: std::pin::Pin<
        Box<dyn futures::Stream<Item = std::io::Result<String>> + Send>,
    > = if let Some(callback) = debug_callback.clone() {
        Box::pin(stdout_lines.inspect(move |result| {
            if let Ok(line) = result {
                callback(line, LineDirection::Stdout);
            }
        }))
    } else {
        Box::pin(stdout_lines)
    };

    // Signal physical stdout EOF so a final stdin write cannot hang on an
    // agent that half-closed stdout and stopped reading.
    let (stdout_eof_tx, stdout_eof_rx) = futures::channel::oneshot::channel();
    let mut stdout_eof_tx = Some(stdout_eof_tx);
    let mut incoming_lines = incoming_lines;
    let incoming_lines: std::pin::Pin<Box<dyn futures::Stream<Item = std::io::Result<String>> + Send>> = Box::pin(futures::stream::poll_fn(move |cx| {
        let next = incoming_lines.as_mut().poll_next(cx);
        if matches!(next, std::task::Poll::Ready(None)) {
            if let Some(tx) = stdout_eof_tx.take() {
                let _ = tx.send(());
            }
        }
        next.map(|line| line.map(|line| line.map(spare_null::without_spare_null)))
    }));
    let incoming_lines = line_filter::incoming(filter.clone(), incoming_lines);

    let outgoing_sink: std::pin::Pin<
        Box<dyn futures::Sink<String, Error = std::io::Error> + Send>,
    > = Box::pin(futures::sink::unfold(
        (child_stdin, debug_callback, Some(stdout_eof_rx), false, oneshot_auth, filter),
        async move |(mut writer, callback, mut stdout_eof_rx, mut stdout_eof_seen, oneshot_auth, filter),
                    line: String| {
            let line = line_filter::outgoing(filter.as_ref(), line);
            if let Some(callback) = callback.as_ref() {
                callback(&line, LineDirection::Stdin);
            }
            let line = match oneshot_auth.as_deref() {
                Some(auth) => auth.carry(line),
                None => line,
            };
            write_line_with_shutdown_timeout(
                &mut writer,
                line,
                &mut stdout_eof_rx,
                &mut stdout_eof_seen,
            )
            .await?;
            Ok::<_, std::io::Error>((writer, callback, stdout_eof_rx, stdout_eof_seen, oneshot_auth, filter))
        },
    ));

    let protocol_future = Box::pin(ConnectTo::<Client>::connect_to(
        agent_client_protocol::Lines::new(outgoing_sink, incoming_lines),
        client,
    ));

    // Race the protocol against child exit (same shape as the crate).
    let main_race = Box::pin(async move {
        match futures::future::select(protocol_future, child_wait).await {
            Either::Left((result, child_wait)) => {
                result?;
                match futures::future::select(child_wait, timer(SHUTDOWN_GRACE_PERIOD)).await {
                    Either::Left((child, _)) => finish_child_exit(child?).await,
                    Either::Right((_, child_wait)) => {
                        log::debug!(
                            "[acp] agent process {pid} did not exit after protocol shutdown; terminating its tree"
                        );
                        drop(child_wait);
                        Ok(())
                    }
                }
            }
            Either::Right((child, protocol_future)) => {
                finish_child_exit(child?).await?;
                match futures::future::select(protocol_future, timer(SHUTDOWN_GRACE_PERIOD)).await {
                    Either::Left((result, _)) => result,
                    Either::Right(_) => {
                        log::debug!(
                            "[acp] protocol transport stayed open after agent process {pid} exited; stopping it"
                        );
                        Ok(())
                    }
                }
            }
        }
    });

    // Collect stderr concurrently; once the main race settles it is moot.
    match futures::future::select(main_race, stderr_future).await {
        Either::Left((result, _)) => result,
        Either::Right(((), main_race)) => main_race.await,
    }
}

#[cfg(test)]
mod bounded_lines_props_tests;
#[cfg(test)]
mod bounded_lines_tests;
#[cfg(test)]
mod spare_null_tests;

#[cfg(test)]
mod relinked_waker;

#[cfg(all(test, windows))]
mod tests;

#[cfg(all(test, unix))]
mod unix_tests;

#[cfg(all(test, unix))]
mod strip_env_tests;
