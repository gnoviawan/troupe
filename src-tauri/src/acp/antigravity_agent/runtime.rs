//! Which Antigravity agent this host runs, and how `agy acp` is pointed at
//! one Account's home.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::{AntigravityAgentService, ANTIGRAVITY_ACP_CONFIG_ID, STRIPPED_CREDENTIALS};
use crate::acp::antigravity_cli::gemini_dir_arg;
use crate::acp::config::AgentConfig;

/// Keeps the login of `agy acp` in a file of its home. Without it every home
/// shares one OS keyring entry.
pub(crate) const CLI_FILE_STORAGE_ENV: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";
const NO_AUTO_UPDATE_ENV: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
const REGISTRY_ID: &str = "antigravity-acp";
const PROBE_TTL: Duration = Duration::from_secs(60);
const MAX_OUTPUT: usize = 256 * 1024;

pub(crate) const NOT_INSTALLED: &str =
    "The Antigravity agent is not installed on this host. Install Google Antigravity in Settings → Agents, then retry.";

/// Flags that move the state of `agy acp`.
const HOME_FLAGS: &[&str] = &["gemini-dir", "app-data-dir", "cli-dir-name"];

/// `args` of an `agy acp` launch with `--gemini-dir` set to `home`. Other
/// flags that move the state are dropped.
pub(crate) fn with_gemini_dir(args: &[String], home: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len() + 2);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let flag = arg
            .strip_prefix("--")
            .or_else(|| arg.strip_prefix('-'))
            .unwrap_or("");
        let name = flag.split('=').next().unwrap_or("");
        if HOME_FLAGS.contains(&name.replace('_', "-").as_str()) {
            if !flag.contains('=') {
                rest.next();
            }
            continue;
        }
        out.push(arg.clone());
    }
    out.push("--gemini-dir".to_string());
    out.push(home.to_string());
    out
}

pub(super) fn cli_config(command: String, args: Vec<String>) -> AgentConfig {
    AgentConfig {
        config_id: Some(ANTIGRAVITY_ACP_CONFIG_ID.to_string()),
        name: "Google Antigravity".to_string(),
        command,
        args,
        env: HashMap::new(),
        allow_terminal: false,
    }
}

/// The Antigravity agent Troupe installed, read from the install manifest.
fn installed(root: &Path) -> Option<AgentConfig> {
    let bytes = std::fs::read(root.join("installed.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let record = manifest
        .get("agents")?
        .as_object()?
        .values()
        .filter_map(|record| {
            serde_json::from_value::<crate::acp::install::InstalledAgent>(record.clone()).ok()
        })
        .find(|record| record.agent_id == REGISTRY_ID)?;
    Path::new(&record.command)
        .is_file()
        .then(|| cli_config(record.command, record.args))
}

type Found = Option<(Instant, Option<PathBuf>)>;

/// Finds the Antigravity agent of this host: the one Troupe installed, else
/// the one a client last started, else a local CLI.
pub(crate) struct Runtime {
    root: PathBuf,
    seen: Mutex<Option<AgentConfig>>,
    probed: Mutex<Found>,
    probe: fn() -> Option<PathBuf>,
}

impl Runtime {
    pub(crate) fn new(root: PathBuf, probe: fn() -> Option<PathBuf>) -> Self {
        Self {
            root,
            seen: Mutex::new(None),
            probed: Mutex::new(None),
            probe,
        }
    }

    /// Remember the agent a client starts.
    pub(crate) fn note(&self, config: &AgentConfig) {
        let mut seen = self.seen.lock();
        if seen
            .as_ref()
            .is_none_or(|old| old.command != config.command || old.args != config.args)
        {
            *seen = Some(cli_config(config.command.clone(), config.args.clone()));
        }
    }

    /// Blocks while it probes for a local CLI.
    pub(crate) fn find(&self) -> Option<AgentConfig> {
        if let Some(config) = installed(&self.root) {
            return Some(config);
        }
        if let Some(config) = self.seen.lock().clone() {
            return Some(config);
        }
        let cached = self
            .probed
            .lock()
            .as_ref()
            .filter(|(at, _)| at.elapsed() < PROBE_TTL)
            .map(|(_, found)| found.clone());
        let found = cached.unwrap_or_else(|| {
            let found = (self.probe)();
            *self.probed.lock() = Some((Instant::now(), found.clone()));
            found
        })?;
        Some(cli_config(
            found.to_string_lossy().into_owned(),
            vec!["acp".to_string(), "--process-per-session".to_string()],
        ))
    }
}

/// The Antigravity agent of `runtime`, found off the async threads.
pub(super) async fn find_agent(runtime: &Arc<Runtime>) -> Option<AgentConfig> {
    let runtime = Arc::clone(runtime);
    tokio::task::spawn_blocking(move || runtime.find())
        .await
        .unwrap_or_else(|_| {
            log::warn!("[acp-antigravity] the agent lookup stopped");
            None
        })
}

impl AntigravityAgentService {
    /// `config` when the client sent one, else the agent this host has.
    pub async fn agent_config(&self, config: Option<AgentConfig>) -> Result<AgentConfig, String> {
        if let Some(config) = config {
            return Ok(config);
        }
        let found = match &self.runtime {
            Some(runtime) => find_agent(runtime).await,
            None => None,
        };
        found.ok_or_else(|| {
            log::warn!("[acp-antigravity] no Antigravity agent is installed or detected");
            NOT_INSTALLED.to_string()
        })
    }

    pub(super) fn note_agent(&self, config: &AgentConfig) {
        if let Some(runtime) = &self.runtime {
            runtime.note(config);
        }
    }
}

/// A command of the CLI behind an `agy acp` launch, with that launch's
/// environment and without API keys.
pub(crate) fn cli_command(config: &AgentConfig, args: &[&str]) -> std::process::Command {
    let mut command = bare_command(config, args);
    crate::process_util::hide_console(&mut command);
    command
}

fn bare_command(config: &AgentConfig, args: &[&str]) -> std::process::Command {
    let mut launch = config.clone();
    launch.args = args.iter().map(ToString::to_string).collect();
    let mut command = match launch.to_mcp_server(None) {
        agent_client_protocol::v1::schema::McpServer::Stdio(stdio) => {
            let mut command = std::process::Command::new(&stdio.command);
            command.args(&stdio.args);
            crate::process_util::clean_appimage_env(&mut command);
            let expand = crate::acp::agent_process::stdio_env::expander();
            for var in &stdio.env {
                if var.name != super::STRIP_ANTIGRAVITY_API_CREDENTIALS {
                    command.env(&var.name, expand(&var.value));
                }
            }
            command
        }
        _ => {
            let mut command = std::process::Command::new(&config.command);
            command.args(args);
            crate::process_util::clean_appimage_env(&mut command);
            command
        }
    };
    for name in STRIPPED_CREDENTIALS {
        command.env_remove(name);
    }
    command.env(NO_AUTO_UPDATE_ENV, "true");
    command
}

/// `agy acp [--gemini-dir <dir>] --login` for the home `config` runs in.
/// `in_terminal` keeps the console of this process on Windows.
pub(crate) fn login_command(config: &AgentConfig, in_terminal: bool) -> std::process::Command {
    let mut command = if in_terminal {
        bare_command(config, &["acp"])
    } else {
        cli_command(config, &["acp"])
    };
    if let Some(dir) = gemini_dir_arg(&config.args) {
        command.arg("--gemini-dir").arg(dir);
    }
    command.arg("--login");
    command
}

pub(crate) struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Run a short CLI command. `None` when it did not start or ran too long.
pub(crate) async fn run(command: std::process::Command, limit: Duration) -> Option<Output> {
    let mut command = tokio::process::Command::from(command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log::warn!(
                "[acp-antigravity] a CLI command did not start: {:?}",
                error.kind()
            );
            return None;
        }
    };
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let text = |bytes: &[u8]| {
                String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_OUTPUT)]).into_owned()
            };
            Some(Output {
                ok: output.status.success(),
                stdout: text(&output.stdout),
                stderr: text(&output.stderr),
            })
        }
        Ok(Err(error)) => {
            log::warn!("[acp-antigravity] a CLI command failed: {:?}", error.kind());
            None
        }
        Err(_) => {
            log::warn!("[acp-antigravity] a CLI command took longer than {limit:?}");
            None
        }
    }
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
pub(crate) mod tests;
