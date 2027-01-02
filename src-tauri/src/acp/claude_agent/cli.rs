//! System Claude CLI probes and the shared `claude` command builder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::auth_env::{process_env, StripScope, CLAUDE_CODE_EXECUTABLE_ENV};
use super::bundled::{self, InstallKind};
use super::{
    node_major_is_supported, probe_node_major_async, resolve_runtime_executable,
    ClaudeRuntimeProbe, CLAUDE_CONFIG_DIR_ENV,
};

const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
/// Most `auth status --json` output read.
const MAX_STATUS_BYTES: u64 = 64 * 1024;
const NODE_REQUIRED: &str =
    "Claude Agent ACP requires Node.js 22 or newer. Install or upgrade Node.js, then restart Troupe.";
pub(super) const CLI_MISSING: &str =
    "Claude Code CLI is not available. Install Claude Agent ACP in Troupe, which brings its own Claude CLI.";

/// What a login probe runs with.
#[derive(Clone)]
pub(super) struct ProbeScope {
    pub(super) config_dir: Option<PathBuf>,
    pub(super) strip: StripScope,
    /// Expanded variables of the launch, over the host's.
    pub(super) env: HashMap<String, String>,
    /// The launch's `CLAUDE_CODE_EXECUTABLE`.
    pub(super) executable: Option<String>,
}

impl ProbeScope {
    /// The scope of an Account's own dir (`None` = the built-in Account).
    pub(super) fn of_account(config_dir: Option<&Path>) -> Self {
        Self {
            config_dir: config_dir.map(Path::to_path_buf),
            strip: StripScope::of_dir(config_dir.is_some()),
            env: HashMap::new(),
            executable: None,
        }
    }
}

pub(super) struct SystemClaudeRuntimeProbe {
    pub(super) install_root: Option<PathBuf>,
}

#[async_trait::async_trait]
impl ClaudeRuntimeProbe for SystemClaudeRuntimeProbe {
    async fn ensure_supported(&self) -> Result<(), String> {
        let path = crate::acp::config::runtime_resolution_path();
        if resolve_runtime_executable("node", &path).is_none()
            || !node_major_is_supported(probe_node_major_async().await)
        {
            return Err(NODE_REQUIRED.to_string());
        }
        Ok(())
    }

    async fn ensure_launchable(
        &self,
        kind: InstallKind,
        executable: Option<&str>,
    ) -> Result<(), String> {
        if kind == InstallKind::Npm {
            self.ensure_supported().await?;
        }
        if find_cli(self.install_root.as_deref(), executable).is_some() {
            return Ok(());
        }
        let named = executable
            .map(str::to_string)
            .or_else(host_executable)
            .is_some_and(|named| !named.trim().is_empty());
        Err(if named {
            "CLAUDE_CODE_EXECUTABLE does not name a Claude Code executable. Fix or unset it, then retry."
                .to_string()
        } else {
            "The Claude Code CLI that comes with Claude Agent ACP is missing. Reinstall Claude Agent ACP, then retry."
                .to_string()
        })
    }

    fn host_env(&self) -> HashMap<String, String> {
        process_env()
    }

    async fn cli_authentication_status(
        &self,
        config_dir: Option<&Path>,
    ) -> Result<Option<bool>, String> {
        self.launch_authentication_status(&ProbeScope::of_account(config_dir))
            .await
    }

    async fn launch_authentication_status(
        &self,
        scope: &ProbeScope,
    ) -> Result<Option<bool>, String> {
        let Some(mut command) =
            scoped_command(self.install_root.as_deref(), &["auth", "status"], scope)?
        else {
            return Ok(None);
        };
        command
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut child = command
            .spawn()
            .map_err(|_| "could not check Claude CLI authentication".to_string())?;
        let result = tokio::time::timeout(STATUS_TIMEOUT, child.wait()).await;
        Ok(match result {
            Ok(Ok(exit)) if exit.success() => Some(true),
            Ok(Ok(exit)) if exit.code() == Some(1) => Some(false),
            Ok(Ok(exit)) => {
                log::warn!("[acp-claude] `claude auth status` exited with {exit}");
                None
            }
            Ok(Err(_)) => None,
            Err(_) => {
                log::warn!("[acp-claude] `claude auth status` timed out");
                None
            }
        })
    }
}

fn host_executable() -> Option<String> {
    std::env::var(CLAUDE_CODE_EXECUTABLE_ENV)
        .ok()
        .filter(|named| !named.trim().is_empty())
}

/// The Claude CLI to run for this host's managed install.
pub(super) fn find_cli(install_root: Option<&Path>, executable: Option<&str>) -> Option<PathBuf> {
    let path = crate::acp::config::runtime_resolution_path();
    let named = executable.map(str::to_string).or_else(host_executable);
    bundled::resolve_cli(named.as_deref(), install_root, &path)
}

/// A `claude <args>` command for one Account's config directory (`None` = the
/// host's own). `Ok(None)` when no CLI is available.
pub(super) fn claude_cli_command(
    install_root: Option<&Path>,
    args: &[&str],
    config_dir: Option<&Path>,
) -> Result<Option<tokio::process::Command>, String> {
    scoped_command(install_root, args, &ProbeScope::of_account(config_dir))
}

/// [`claude_cli_command`] on the login-shell `PATH`, in `scope`.
fn scoped_command(
    install_root: Option<&Path>,
    args: &[&str],
    scope: &ProbeScope,
) -> Result<Option<tokio::process::Command>, String> {
    let path = crate::acp::config::runtime_resolution_path();
    let named = scope.executable.clone().or_else(host_executable);
    let Some(cli_path) = bundled::resolve_cli(named.as_deref(), install_root, &path) else {
        return Ok(None);
    };
    let cli = crate::pty::manager::resolve_spawn_program(
        cli_path
            .to_str()
            .ok_or_else(|| "Claude CLI path is not valid Unicode".to_string())?,
    )?;
    let mut command = std::process::Command::new(cli.program);
    crate::process_util::background_command_hygiene(&mut command);
    command
        .args(cli.prepend_args)
        .args(args)
        .env("PATH", path)
        .envs(&scope.env);
    scope_env(&mut command, scope.config_dir.as_deref(), scope.strip);
    Ok(Some(tokio::process::Command::from(command)))
}

/// Point a Claude child at `config_dir` and remove what `strip` names.
pub(super) fn scope_env(
    command: &mut std::process::Command,
    config_dir: Option<&Path>,
    strip: StripScope,
) {
    strip.apply(command);
    crate::acp::agent_process::child_env::remove_server_secrets(command);
    if let Some(dir) = config_dir {
        command.env(CLAUDE_CONFIG_DIR_ENV, dir);
    }
}

/// Whether `claude auth status --json` reports credentials for an Account's
/// dir. The output holds account details: only the verdict leaves, and
/// nothing of it is logged.
pub(super) async fn json_login_state(
    install_root: Option<&Path>,
    config_dir: Option<&Path>,
) -> Option<bool> {
    use tokio::io::AsyncReadExt as _;
    let mut command =
        claude_cli_command(install_root, &["auth", "status", "--json"], config_dir).ok()??;
    let mut child = command
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let read = async {
        let mut output = Vec::new();
        stdout.take(MAX_STATUS_BYTES).read_to_end(&mut output).await.ok()?;
        let exit = child.wait().await.ok()?;
        Some((output, exit.code()))
    };
    let (output, code) = tokio::time::timeout(STATUS_TIMEOUT, read).await.ok()??;
    // A signed-out CLI exits 1 and still prints its JSON. A CLI without
    // `--json` support is judged by its exit code only when it succeeded.
    crate::acp::claude_accounts::usage::auth::parse_login_state(&String::from_utf8_lossy(&output))
        .or((code == Some(0)).then_some(true))
}
