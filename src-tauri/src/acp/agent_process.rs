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

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::McpServer;
use agent_client_protocol::{Client, ConnectTo, LineDirection, Role};
use futures::future::{BoxFuture, Either, Fuse, FutureExt as _};

use crate::acp::v2_bridge::wire::{self, LineSink, Lines, Offer};

mod antigravity_mcp;
mod bounded_lines;
pub(crate) mod child_env;
mod claude_oneshot;
mod line_filter;
mod side_process;
pub(crate) use side_process::{SideError, SideProcess};
mod spare_null;
mod stderr;
pub(crate) mod stdio_env;
mod vendor_layer;
mod vendor_link;

use stderr::drain_stderr;
use stdio_env::apply_stdio_env;

type DebugCallback = Arc<dyn Fn(&str, LineDirection) + Send + Sync + 'static>;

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
    v2_offer: Option<Offer>,
    vendor: Option<crate::acp::vendor::Setup>,
    names_mcp_calls: bool,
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
            v2_offer: None,
            vendor: None,
            names_mcp_calls: false,
            oneshot_auth: None,
            filter: None,
        }
    }

    /// Offer ACP v2 first. The client speaks v1 either way: an agent that
    /// takes the offer is bridged, and any other starts again as a fresh
    /// process that never saw it.
    #[must_use]
    pub fn with_v2_offer(mut self, offer: Option<Offer>) -> Self {
        self.v2_offer = offer;
        self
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

    /// Give the MCP tool calls of `agy acp` the shape other agents use.
    #[must_use]
    pub fn with_named_mcp_calls(mut self, on: bool) -> Self {
        self.names_mcp_calls = on;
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
    pub(crate) fn with_filter(
        mut self,
        filter: Option<crate::acp::vendor::claude::Claude>,
    ) -> Self {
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
        let mut server = self.server;
        let mut adapter = None;
        if let Some(vendor) = self.vendor {
            if self.v2_offer.is_none() || !vendor.takes_v2() {
                return vendor_link::connect(server, self.debug_callback, vendor, client).await;
            }
            adapter = Some(vendor.start(&mut server));
        }
        let open = || {
            open(
                &server,
                self.debug_callback.clone(),
                self.exit_grace,
                self.oneshot_auth.clone(),
            )
        };
        let mut wire = open()?;
        if let Some(offer) = &self.v2_offer {
            match wire.offer_v2(offer).await {
                Ok(bridged) => wire = bridged,
                Err(reason) => {
                    log::warn!(
                        "[acp-v2] the agent does not take ACP v2 ({reason}); starting it again on v1"
                    );
                    (offer.refused)();
                    wire = open()?;
                }
            }
        }
        if self.names_mcp_calls {
            // After the v2 bridge, so that it always reads v1 frames.
            use futures::TryStreamExt as _;
            wire.incoming = Box::pin(wire.incoming.map_ok(antigravity_mcp::with_named_mcp_call));
        }
        if let Some(adapter) = adapter {
            (wire.outgoing, wire.incoming) =
                vendor_layer::layered(adapter, wire.outgoing, wire.incoming);
        }
        // On the host side of a bridge, so the filter always reads v1.
        (wire.outgoing, wire.incoming) =
            line_filter::wrap(self.filter, wire.outgoing, wire.incoming);
        run(wire, client).await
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

/// A running agent process: its protocol lines, and the stderr future that
/// must be polled for it to stay healthy.
struct Wire {
    outgoing: LineSink,
    incoming: Lines,
    stderr: Fuse<BoxFuture<'static, ()>>,
    stderr_rx: futures::channel::oneshot::Receiver<String>,
    guard: TreeGuard,
}

impl Wire {
    /// This process on v2 behind a bridge. Otherwise the reason, once the
    /// process is over.
    async fn offer_v2(mut self, offer: &Offer) -> Result<Self, String> {
        let started = std::time::Instant::now();
        let answer = Box::pin(wire::offer(offer, &mut self.outgoing, &mut self.incoming));
        let taken = match futures::future::select(answer, &mut self.stderr).await {
            Either::Left((taken, _)) => taken,
            Either::Right(((), answer)) => answer.await,
        };
        let taken = match taken {
            Ok(taken) => taken,
            Err(reason) => {
                self.end().await;
                return Err(reason);
            }
        };
        log::info!(
            "[acp-v2] agent process {} took ACP v2 in {}ms",
            self.guard.pid,
            started.elapsed().as_millis()
        );
        (self.outgoing, self.incoming) = wire::bridged(taken, self.outgoing, self.incoming);
        Ok(self)
    }

    /// End the process here, so that it does not run next to the one after it.
    async fn end(mut self) {
        drop(self.outgoing);
        let grace = self.guard.drop_grace.take();
        let grace = grace.unwrap_or(SHUTDOWN_GRACE_PERIOD);
        let exit = Box::pin(tokio::time::timeout(grace, self.guard.wait()));
        let exited = match futures::future::select(exit, &mut self.stderr).await {
            Either::Left((exited, _)) => exited,
            Either::Right(((), exit)) => exit.await,
        };
        self.guard.terminate();
        if exited.is_err() {
            log::debug!("[acp] the agent process did not exit within {grace:?}; terminated it");
            let _ = tokio::time::timeout(SHUTDOWN_GRACE_PERIOD, self.guard.wait()).await;
        }
    }
}

fn open(
    server: &McpServer,
    debug_callback: Option<DebugCallback>,
    exit_grace: Duration,
    oneshot_auth: Option<Arc<claude_oneshot::OneshotAuth>>,
) -> Result<Wire, agent_client_protocol::Error> {
    use futures::io::BufReader;
    use futures::StreamExt as _;

    let (child_stdin, child_stdout, child_stderr, mut guard) = process::spawn(server)?;
    guard.drop_grace = (exit_grace > SHUTDOWN_GRACE_PERIOD).then_some(exit_grace);

    let (stderr_tx, stderr_rx) = futures::channel::oneshot::channel::<String>();
    let stderr_callback = debug_callback.clone();
    let stderr = async move {
        let captured = drain_stderr(child_stderr, stderr_callback).await;
        drop(stderr_tx.send(captured));
    };

    // Bounded so an agent that never ends a line cannot exhaust memory; an
    // oversized line fails the connection (#1597).
    let stdout_lines = bounded_lines::bounded_lines(
        BufReader::new(child_stdout),
        bounded_lines::MAX_AGENT_STDOUT_LINE_BYTES,
    );
    let incoming_lines: Lines = if let Some(callback) = debug_callback.clone() {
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
    let incoming_lines = Box::pin(futures::stream::poll_fn(move |cx| {
        let next = incoming_lines.as_mut().poll_next(cx);
        if matches!(next, std::task::Poll::Ready(None)) {
            if let Some(tx) = stdout_eof_tx.take() {
                let _ = tx.send(());
            }
        }
        next.map(|line| line.map(|line| line.map(spare_null::without_spare_null)))
    }));

    let outgoing_sink: LineSink = Box::pin(futures::sink::unfold(
        (
            child_stdin,
            debug_callback,
            Some(stdout_eof_rx),
            false,
            oneshot_auth,
        ),
        async move |(
            mut writer,
            callback,
            mut stdout_eof_rx,
            mut stdout_eof_seen,
            oneshot_auth,
        ),
                    line: String| {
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
            Ok::<_, std::io::Error>((
                writer,
                callback,
                stdout_eof_rx,
                stdout_eof_seen,
                oneshot_auth,
            ))
        },
    ));

    Ok(Wire {
        outgoing: outgoing_sink,
        incoming: incoming_lines,
        stderr: stderr.boxed().fuse(),
        stderr_rx,
        guard,
    })
}

async fn run(
    wire: Wire,
    client: impl ConnectTo<<Client as Role>::Counterpart>,
) -> Result<(), agent_client_protocol::Error> {
    let Wire {
        outgoing,
        incoming,
        stderr,
        stderr_rx,
        guard,
    } = wire;
    let pid = guard.pid;
    let child = wait_for_child(guard, stderr_rx).boxed();
    let protocol_future = Box::pin(ConnectTo::<Client>::connect_to(
        agent_client_protocol::Lines::new(outgoing, incoming),
        client,
    ));

    // Race the protocol against child exit (same shape as the crate).
    let main_race = Box::pin(async move {
        match futures::future::select(protocol_future, child).await {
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
    match futures::future::select(main_race, stderr).await {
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
mod antigravity_mcp_tests;

#[cfg(test)]
mod relinked_waker;

#[cfg(all(test, windows))]
mod tests;

#[cfg(all(test, unix))]
mod unix_tests;

#[cfg(all(test, unix))]
mod strip_env_tests;
