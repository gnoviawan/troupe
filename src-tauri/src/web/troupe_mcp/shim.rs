//! The `troupe mcp` helper: an MCP server over stdio that relays every
//! message to the desktop's local `/mcp`, so an AI tool on this computer adds
//! Troupe with a command (`~/.troupe/bin/troupe mcp`) and no token.
//!
//! - Each request re-reads the discovery file (`mcp-endpoint.json`), so a port
//!   fallback or a rotated token needs no change in the AI tool.
//! - While Troupe is closed or Troupe MCP is off, `initialize` still succeeds
//!   and every other request gets an error that says what to do, instead of
//!   the helper exiting.
//! - When Troupe restarts and forgets the MCP session, the helper initializes
//!   again with the client's own `initialize` and retries once.
//!
//! The desktop installs a launcher script at `~/.troupe/bin/troupe` that runs
//! the app binary with [`SHIM_ARG`] and the discovery file's path. stderr
//! carries short `[troupe-mcp-helper]` lines; never the token.

use std::path::{Path, PathBuf};

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use super::discovery::{self, Endpoint};

/// The argument that runs the helper: `<app> --troupe-mcp <discovery file>`.
pub const SHIM_ARG: &str = "--troupe-mcp";
const SESSION_HEADER: &str = "mcp-session-id";
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
/// JSON-RPC server error code for "Troupe is not reachable".
const UNREACHABLE: i64 = -32000;

/// The discovery file the helper was started with, when this process is the
/// helper (`<app> --troupe-mcp <file> [mcp]`).
#[must_use]
pub fn invocation(args: &[String]) -> Option<PathBuf> {
    match args {
        [_, flag, file, ..] if flag == SHIM_ARG => Some(PathBuf::from(file)),
        _ => None,
    }
}

/// Run the helper on stdin/stdout until stdin closes. Returns the exit code.
#[must_use]
pub fn run(discovery_file: &Path) -> i32 {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("[troupe-mcp-helper] could not start: {error}");
            return 1;
        }
    };
    let file = discovery_file.to_path_buf();
    runtime.block_on(async move {
        let stdin = tokio::io::BufReader::new(tokio::io::stdin());
        let stdout = tokio::io::stdout();
        relay(stdin, stdout, &file).await
    })
}

/// What the helper remembers between messages.
#[derive(Default)]
struct Relay {
    client: Option<reqwest::Client>,
    session: Option<String>,
    protocol: Option<String>,
    /// The client's `initialize`, replayed when Troupe lost the session.
    initialize: Option<Value>,
    /// `initialize` was answered here while Troupe was unreachable, so Troupe
    /// has not seen it yet: replay it before the next request that reaches
    /// Troupe.
    pending_initialize: bool,
}

/// Relay newline-delimited JSON-RPC from `input` to Troupe and the replies to
/// `output`. Returns 0 when `input` ends.
pub async fn relay<R, W>(input: R, mut output: W, discovery_file: &Path) -> i32
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut state = Relay::default();
    let mut lines = input.lines();
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => return 0,
            Err(error) => {
                eprintln!("[troupe-mcp-helper] stdin failed: {error}");
                return 1;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            eprintln!("[troupe-mcp-helper] skipped a line that is not JSON");
            continue;
        };
        for reply in state.handle(message, discovery_file).await {
            let mut text = reply.to_string();
            text.push('\n');
            if output.write_all(text.as_bytes()).await.is_err() || output.flush().await.is_err() {
                return 0;
            }
        }
    }
}

/// Why a request did not reach Troupe.
enum Unreachable {
    /// No discovery file: Troupe is closed or Troupe MCP is off.
    NotRunning,
    /// Troupe answered with an HTTP error and this message.
    Refused(String),
    /// The connection failed.
    Down(String),
}

impl Unreachable {
    fn message(&self) -> String {
        match self {
            Self::NotRunning | Self::Down(_) => {
                "Troupe is not running, or Troupe MCP is off. Open \
                Troupe and turn on Settings → Troupe MCP, then try again."
                    .to_string()
            }
            Self::Refused(message) => message.clone(),
        }
    }
}

impl Relay {
    async fn handle(&mut self, message: Value, file: &Path) -> Vec<Value> {
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        let id = message.get("id").cloned();
        if method.as_deref() == Some("initialize") {
            self.initialize = Some(message.clone());
            self.session = None;
        }
        match self.post(&message, file).await {
            Ok(replies) => replies,
            Err(unreachable) => {
                if let Unreachable::Down(reason) = &unreachable {
                    eprintln!("[troupe-mcp-helper] Troupe did not answer: {reason}");
                }
                match (method.as_deref(), id) {
                    (Some("initialize"), Some(id)) => {
                        self.pending_initialize = true;
                        vec![offline_initialize(&message, id)]
                    }
                    (_, Some(id)) if method.is_some() => vec![json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": UNREACHABLE, "message": unreachable.message()}
                    })],
                    // Notifications and responses have no one to tell.
                    _ => Vec::new(),
                }
            }
        }
    }

    /// Send `message`, initializing again once when Troupe lost the session.
    async fn post(&mut self, message: &Value, file: &Path) -> Result<Vec<Value>, Unreachable> {
        let endpoint = discovery::read(file).ok_or(Unreachable::NotRunning)?;
        if self.pending_initialize && !is_initialize(message) {
            self.replay_initialize(&endpoint).await?;
            self.pending_initialize = false;
        }
        match self.send(&endpoint, message).await? {
            Sent::Replies(replies) => Ok(replies),
            Sent::SessionLost => {
                eprintln!("[troupe-mcp-helper] Troupe forgot the session; initializing again");
                self.session = None;
                if !is_initialize(message) {
                    self.replay_initialize(&endpoint).await?;
                }
                match self.send(&endpoint, message).await? {
                    Sent::Replies(replies) => Ok(replies),
                    Sent::SessionLost => Err(Unreachable::Refused(
                        "Troupe did not accept a new MCP session. Restart the AI tool's \
                         connection to Troupe."
                            .to_string(),
                    )),
                }
            }
        }
    }

    /// Send the client's `initialize` and `notifications/initialized` to
    /// Troupe again, so it opens a session for this helper.
    async fn replay_initialize(&mut self, endpoint: &Endpoint) -> Result<(), Unreachable> {
        let Some(mut replay) = self.initialize.clone() else {
            return Ok(());
        };
        eprintln!("[troupe-mcp-helper] opening the MCP session with Troupe");
        replay["id"] = json!("troupe-mcp-helper-reinit");
        self.send(endpoint, &replay).await?;
        let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        self.send(endpoint, &initialized).await?;
        Ok(())
    }

    async fn send(&mut self, endpoint: &Endpoint, message: &Value) -> Result<Sent, Unreachable> {
        let client = self
            .client
            .get_or_insert_with(|| {
                reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .unwrap_or_default()
            })
            .clone();
        let url = format!("http://127.0.0.1:{}/mcp", endpoint.port);
        let response = client
            .post(url)
            .headers(self.headers(endpoint))
            .body(message.to_string())
            .send()
            .await
            .map_err(|error| Unreachable::Down(error.without_url().to_string()))?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND && self.session.is_some() {
            return Ok(Sent::SessionLost);
        }
        if let Some(session) = response
            .headers()
            .get(SESSION_HEADER)
            .and_then(|value| value.to_str().ok())
        {
            self.session = Some(session.to_string());
        }
        let is_stream = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/event-stream"));
        let body = response
            .text()
            .await
            .map_err(|error| Unreachable::Down(error.without_url().to_string()))?;
        if !status.is_success() {
            return Err(Unreachable::Refused(refusal_message(status, &body)));
        }
        let replies = if is_stream {
            sse_messages(&body)
        } else {
            serde_json::from_str::<Value>(&body)
                .ok()
                .into_iter()
                .collect()
        };
        if is_initialize(message) {
            if let Some(version) = replies
                .iter()
                .find_map(|reply| reply["result"]["protocolVersion"].as_str())
            {
                self.protocol = Some(version.to_string());
            }
        }
        Ok(Sent::Replies(replies))
    }

    fn headers(&self, endpoint: &Endpoint) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/event-stream"),
        );
        if let Ok(value) = HeaderValue::from_str(&format!("Bearer {}", endpoint.token)) {
            headers.insert(AUTHORIZATION, value);
        }
        if let Some(value) = self
            .session
            .as_deref()
            .and_then(|session| HeaderValue::from_str(session).ok())
        {
            headers.insert(SESSION_HEADER, value);
        }
        if let Some(value) = self
            .protocol
            .as_deref()
            .and_then(|version| HeaderValue::from_str(version).ok())
        {
            headers.insert(PROTOCOL_HEADER, value);
        }
        headers
    }
}

enum Sent {
    Replies(Vec<Value>),
    SessionLost,
}

fn is_initialize(message: &Value) -> bool {
    message.get("method").and_then(Value::as_str) == Some("initialize")
}

/// The JSON-RPC messages of an SSE body (`data:` lines; empty priming events
/// and pings are skipped).
pub(crate) fn sse_messages(body: &str) -> Vec<Value> {
    body.lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim)
        .filter(|data| data.starts_with('{'))
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect()
}

/// What an HTTP refusal tells the calling AI.
pub(crate) fn refusal_message(status: reqwest::StatusCode, body: &str) -> String {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return "Troupe refused the helper's token. Open Troupe so the helper picks up the \
                current token, then try again."
            .to_string();
    }
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|body| body["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| format!("Troupe answered {status}."))
}

/// A successful `initialize` while Troupe is unreachable, so the AI tool keeps
/// the server and its later calls get a clear error.
pub(crate) fn offline_initialize(request: &Value, id: Value) -> Value {
    let version = request["params"]["protocolVersion"]
        .as_str()
        .unwrap_or("2025-06-18");
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "protocolVersion": version,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "troupe", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Troupe is not running, or Troupe MCP is off. Ask the user to open \
                Troupe and turn on Settings → Troupe MCP, then reconnect."
        }
    })
}

/// Where the launcher script lives: `~/.troupe/bin/troupe` (`troupe.cmd` on
/// Windows).
#[must_use]
pub fn launcher_path() -> Option<PathBuf> {
    let home = crate::acp::quick_chat::home_dir()?;
    let name = if cfg!(windows) {
        "troupe.cmd"
    } else {
        "troupe"
    };
    Some(home.join(".troupe").join("bin").join(name))
}

/// The launcher's text: run `exe` as the helper with `discovery_file`.
#[must_use]
pub fn launcher_script(exe: &Path, discovery_file: &Path) -> String {
    if cfg!(windows) {
        format!(
            "@echo off\r\n\"{}\" {SHIM_ARG} \"{}\" %*\r\n",
            exe.display(),
            discovery_file.display()
        )
    } else {
        format!(
            "#!/bin/sh\n# Installed by Troupe: runs the Troupe MCP helper. Settings → Troupe MCP removes it.\nexec '{}' {SHIM_ARG} '{}' \"$@\"\n",
            shell_quote(exe),
            shell_quote(discovery_file)
        )
    }
}

/// `path` for a single-quoted POSIX shell word.
fn shell_quote(path: &Path) -> String {
    path.display().to_string().replace('\'', "'\\''")
}

/// Install or refresh the launcher for the running app binary.
///
/// # Errors
/// The home directory is unknown or the script could not be written.
pub fn install_launcher(discovery_file: &Path) -> Result<PathBuf, String> {
    let launcher = launcher_path().ok_or("the home folder is unknown")?;
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let script = launcher_script(&exe, discovery_file);
    if std::fs::read_to_string(&launcher).ok().as_deref() == Some(script.as_str()) {
        return Ok(launcher);
    }
    if let Some(dir) = launcher.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    std::fs::write(&launcher, script).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| error.to_string())?;
    }
    log::info!(
        "[troupe-mcp] installed the helper at {}",
        launcher.display()
    );
    Ok(launcher)
}

/// Remove the launcher; a missing one is fine.
///
/// # Errors
/// The script could not be removed.
pub fn remove_launcher() -> Result<(), String> {
    let Some(launcher) = launcher_path() else {
        return Ok(());
    };
    match std::fs::remove_file(&launcher) {
        Ok(()) => {
            log::info!("[troupe-mcp] removed the helper at {}", launcher.display());
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}
