//! The Antigravity login probe.
//!
//! For `agy acp`, the built-in Account asks `agy login --status`, because its
//! login is usually in the OS keyring. An added Account keeps its login in a
//! token file of its own home. The older `agy_acp_server` has token files of
//! its own and, on macOS, a keychain entry. Files are only checked for
//! presence. Nothing here logs a path, a token, an email or an account id.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::runtime::{self, Runtime};
use super::AntigravityLoginStatus;
use crate::acp::antigravity_accounts::{links, AntigravityAccountStore};
use crate::acp::antigravity_cli::is_cli_launch;
use crate::acp::config::AgentConfig;

/// The agent's own directory under a home.
const AGENT_DIR: &str = crate::acp::antigravity_accounts::links::AGENT_DIR;
/// The consumer Google login.
pub(crate) const TOKEN_FILE: &str = "acp_token.json";
/// The Gemini Enterprise login.
pub(crate) const BUSINESS_TOKEN_FILE: &str = "acp_business_token.json";
/// Keychain service and accounts of the agent's macOS login.
const KEYCHAIN_SERVICE: &str = "gemini";
const KEYCHAIN_ACCOUNTS: [&str; 2] = ["antigravity-acp", "antigravity-acp-business"];
const KEYCHAIN_TIMEOUT: Duration = Duration::from_secs(10);
/// Every token file of `agy acp` starts so (`…-unified`, `…-unified-session`).
const CLI_TOKEN_PREFIX: &str = "antigravity-oauth-token";
const STATUS_TIMEOUT: Duration = Duration::from_secs(15);
const SIGNED_IN_TTL: Duration = Duration::from_secs(120);
const SIGNED_OUT_TTL: Duration = Duration::from_secs(20);

/// The two token files of `home`, consumer first.
pub(crate) fn token_files(home: &Path) -> [PathBuf; 2] {
    let dir = home.join(AGENT_DIR);
    [dir.join(TOKEN_FILE), dir.join(BUSINESS_TOKEN_FILE)]
}

pub(crate) fn token_file_login(home: &Path) -> Option<bool> {
    any_token(token_files(home))
}

/// The token files `agy acp` keeps in `home`.
fn cli_token_files(home: &Path) -> std::io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(home.join(links::CLI_DIR)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(CLI_TOKEN_PREFIX)
        {
            files.push(entry.path());
        }
    }
    Ok(files)
}

pub(crate) fn cli_token_login(home: &Path) -> Option<bool> {
    match cli_token_files(home) {
        Ok(files) => any_token(files),
        Err(error) => {
            log::warn!(
                "[antigravity-accounts] could not list login files: {:?}",
                error.kind()
            );
            None
        }
    }
}

/// What `agy login --status` said. It exits 1 both when signed out and when
/// it could not verify the login, for example offline.
pub(crate) fn status_login(output: &runtime::Output) -> Option<bool> {
    if output.ok {
        return Some(true);
    }
    let said = format!("{}\n{}", output.stderr, output.stdout).to_lowercase();
    (!said.contains("could not verify") && said.contains("not signed in")).then_some(false)
}

fn any_token(files: impl IntoIterator<Item = PathBuf>) -> Option<bool> {
    let mut unreadable = false;
    for path in files {
        match std::fs::metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() > 0 => return Some(true),
            Ok(meta) if meta.is_file() => {}
            Ok(_) => {
                log::warn!("[antigravity-accounts] a login file is not a file");
                unreadable = true;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                log::warn!(
                    "[antigravity-accounts] could not check a login file: {:?}",
                    error.kind()
                );
                unreadable = true;
            }
        }
    }
    if unreadable {
        None
    } else {
        Some(false)
    }
}

/// Whether the agent's macOS keychain entry exists. `security` without `-w`
/// neither prints the secret nor prompts. `None` when it could not run.
#[cfg(target_os = "macos")]
pub(crate) async fn keychain_login() -> Option<bool> {
    let mut failed = false;
    for account in KEYCHAIN_ACCOUNTS {
        let mut command = tokio::process::Command::new("/usr/bin/security");
        command
            .args([
                "find-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                account,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        match tokio::time::timeout(KEYCHAIN_TIMEOUT, command.status()).await {
            Ok(Ok(status)) if status.success() => return Some(true),
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                log::warn!(
                    "[antigravity-accounts] keychain lookup could not start: {:?}",
                    error.kind()
                );
                failed = true;
            }
            Err(_) => {
                log::warn!("[antigravity-accounts] keychain lookup timed out");
                failed = true;
            }
        }
    }
    if failed {
        None
    } else {
        Some(false)
    }
}

#[cfg(not(target_os = "macos"))]
#[allow(clippy::unused_async)]
pub(crate) async fn keychain_login() -> Option<bool> {
    let _ = (KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNTS, KEYCHAIN_TIMEOUT);
    Some(false)
}

/// The login of a managed home. A whole-folder link left by an earlier build
/// shows the host's login, which is not this home's.
fn account_cli_login(home: &Path) -> Option<bool> {
    let linked = std::fs::symlink_metadata(home.join(links::CLI_DIR))
        .is_ok_and(|meta| meta.file_type().is_symlink());
    if linked {
        return Some(false);
    }
    cli_token_login(home)
}

#[derive(Default)]
pub(super) struct SystemAntigravityLoginProbe {
    runtime: Option<Arc<Runtime>>,
    /// The last answer of `agy login --status` for the built-in Account.
    host: Mutex<Option<(Instant, Option<bool>)>>,
    /// One status command at a time.
    asking: tokio::sync::Mutex<()>,
    /// Counts `forget` calls, so an answer asked for before one is not kept.
    forgotten: AtomicU64,
}

impl SystemAntigravityLoginProbe {
    pub(super) fn new(runtime: Arc<Runtime>) -> Self {
        Self {
            runtime: Some(runtime),
            ..Self::default()
        }
    }

    async fn agent(&self) -> Option<AgentConfig> {
        runtime::find_agent(self.runtime.as_ref()?).await
    }

    fn cached(&self) -> Option<Option<bool>> {
        let (at, state) = (*self.host.lock())?;
        let ttl = if state == Some(true) {
            SIGNED_IN_TTL
        } else {
            SIGNED_OUT_TTL
        };
        (at.elapsed() < ttl).then_some(state)
    }

    async fn host_cli_login(&self, agent: &AgentConfig, dir: &Path) -> Option<bool> {
        if let Some(state) = self.cached() {
            return state;
        }
        let _one = self.asking.lock().await;
        if let Some(state) = self.cached() {
            return state;
        }
        let asked = self.forgotten.load(Ordering::SeqCst);
        let command = runtime::cli_command(agent, &["login", "--status"]);
        let mut state = runtime::run(command, STATUS_TIMEOUT)
            .await
            .and_then(|output| status_login(&output));
        if state.is_none() {
            log::warn!("[antigravity-accounts] `agy login --status` gave no answer");
            if cli_token_login(dir) == Some(true) {
                state = Some(true);
            }
        }
        let mut host = self.host.lock();
        if self.forgotten.load(Ordering::SeqCst) == asked {
            *host = Some((Instant::now(), state));
        }
        state
    }
}

#[async_trait::async_trait]
impl AntigravityLoginStatus for SystemAntigravityLoginProbe {
    async fn login_status(&self, home: Option<&Path>) -> Result<Option<bool>, String> {
        let Some(dir) = home
            .map(Path::to_path_buf)
            .or_else(AntigravityAccountStore::host_shared_dir)
        else {
            return Ok(None);
        };
        let agent = self.agent().await;
        match agent {
            Some(agent) if is_cli_launch(&agent) => {
                return Ok(match home {
                    None => self.host_cli_login(&agent, &dir).await,
                    Some(_) => account_cli_login(&dir),
                });
            }
            // No agent found: either kind of login file counts.
            None if self.runtime.is_some() && cli_token_login(&dir) == Some(true) => {
                return Ok(Some(true));
            }
            _ => {}
        }
        let from_file = token_file_login(&dir);
        if home.is_none() && from_file == Some(false) {
            // The built-in Account runs without the file-storage flag, so on
            // macOS its login is in the keychain.
            return Ok(keychain_login().await);
        }
        Ok(from_file)
    }

    async fn launch_login_status(
        &self,
        home: &Path,
        config: &AgentConfig,
    ) -> Result<Option<bool>, String> {
        Ok(if is_cli_launch(config) {
            account_cli_login(home)
        } else {
            token_file_login(home)
        })
    }

    fn forget(&self) {
        let mut host = self.host.lock();
        self.forgotten.fetch_add(1, Ordering::SeqCst);
        *host = None;
    }

    /// Delete the token files of a non-host home. The host home (`None`) is
    /// never signed out here.
    async fn logout(&self, home: Option<&Path>) -> Result<(), String> {
        let Some(dir) = home else {
            return Ok(());
        };
        let mut failed = false;
        let mut files = token_files(dir).to_vec();
        if links::cli_dir_is_private(dir) {
            match cli_token_files(dir) {
                Ok(more) => files.extend(more),
                Err(_) => failed = true,
            }
        }
        for path in files {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    log::warn!(
                        "[antigravity-accounts] could not delete a login file: {:?}",
                        error.kind()
                    );
                    failed = true;
                }
            }
        }
        if failed {
            Err("Antigravity sign-out did not finish".to_string())
        } else {
            log::info!("[antigravity-accounts] login files deleted");
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod tests;
