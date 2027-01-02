//! Prepares the environment of one managed Claude launch.

use std::collections::HashMap;

use super::auth_env::{
    self, StripScope, CLAUDE_API_KEY_LAUNCH, CLAUDE_CODE_EXECUTABLE_ENV, STRIP_CLAUDE_CREDENTIALS,
};
use super::bundled::{self, InstallKind};
use super::cli::ProbeScope;
use super::{
    effective_config_dir, ClaudeAccountStore, ClaudeAgentService, ClaudeAuthMode, ClaudeLaunchAuth,
    ConfigDirSource, LaunchChat, ANTHROPIC_API_KEY_ENV, API_KEY_ACCOUNT, CLAUDE_CONFIG_DIR_ENV,
};
use crate::acp::config::AgentConfig;

/// The login probe gave no answer. Untagged: a retry may succeed, and signing
/// in again would not help.
pub(super) const STATUS_UNKNOWN: &str =
    "Could not check whether Claude Code is signed in: `claude auth status` gave no answer. Retry in a moment.";

fn remove(env: &mut HashMap<String, String>, name: &str) {
    env.retain(|key, _| !auth_env::same_name(key, name));
}

impl ClaudeAgentService {
    pub(super) async fn prepare_launch(
        &self,
        config: &mut AgentConfig,
        kind: InstallKind,
        project_id: Option<&str>,
        chat: &LaunchChat,
    ) -> Result<ClaudeLaunchAuth, String> {
        // Only this gate sets the markers.
        remove(&mut config.env, STRIP_CLAUDE_CREDENTIALS);
        remove(&mut config.env, CLAUDE_API_KEY_LAUNCH);

        let mode = self.auth_mode();
        let base = auth_env::process_env();
        let mut env = auth_env::expanded(&config.env, &base);
        let executable = match mode {
            Ok(ClaudeAuthMode::ClaudeCode) => auth_env::lookup(&env, CLAUDE_CODE_EXECUTABLE_ENV)
                .filter(|named| !named.trim().is_empty())
                .map(str::to_string),
            _ => None,
        };
        if let Err(reason) = self
            .runtime_probe
            .ensure_launchable(kind, executable.as_deref())
            .await
        {
            log::warn!("[acp-claude] managed config rejected: {reason}");
            // Missing Claude CLI / Node runtime: nothing a retry can fix.
            return Err(crate::acp::manager::agent_unavailable(reason));
        }
        let auth = match mode {
            Ok(ClaudeAuthMode::ClaudeCode) => {
                let scope = ProbeScope {
                    executable,
                    ..ProbeScope::of_account(None)
                };
                self.prepare_claude_code(config, &mut env, scope, project_id, chat)
                    .await?
            }
            Ok(ClaudeAuthMode::ApiKey) => self.prepare_api_key(config, kind)?,
            Err(error) => {
                log::warn!("[acp-claude] managed config rejected: {error}");
                return Err(error);
            }
        };
        if kind == InstallKind::Npm {
            self.name_fallback_cli(config);
        }
        Ok(auth)
    }

    async fn prepare_claude_code(
        &self,
        config: &mut AgentConfig,
        env: &mut HashMap<String, String>,
        mut scope: ProbeScope,
        project_id: Option<&str>,
        chat: &LaunchChat,
    ) -> Result<ClaudeLaunchAuth, String> {
        let account = self.resolve_account(project_id, chat);
        if let Some(dir) = auth_env::lookup(env, CLAUDE_CONFIG_DIR_ENV).map(str::to_string) {
            remove(env, CLAUDE_CONFIG_DIR_ENV);
            env.insert(CLAUDE_CONFIG_DIR_ENV.to_string(), dir);
        }
        let (config_dir, source) = effective_config_dir(
            env,
            account.config_dir.as_deref(),
            ClaudeAccountStore::host_home_dir().as_deref(),
        );
        if source == ConfigDirSource::ProjectEnv && account.config_dir.is_some() {
            log::info!(
                "[acp-claude] the project env CLAUDE_CONFIG_DIR overrides the project's linked Claude profile"
            );
        }
        let strip = StripScope::of_dir(source == ConfigDirSource::Linked);
        let driving = match strip {
            StripScope::Default => {
                auth_env::driving_credential(env, &self.runtime_probe.host_env())
            }
            StripScope::Linked => None,
        };
        scope.config_dir.clone_from(&config_dir);
        scope.strip = strip;
        scope.env = auth_env::probe_env(env);
        scope.env.retain(|name, _| !strip.strips(name));

        match self
            .runtime_probe
            .launch_authentication_status(&scope)
            .await
        {
            Ok(Some(true)) => {}
            Ok(Some(false)) => {
                log::warn!(
                    "[acp-claude] managed config rejected: {} profile is not signed in",
                    source.label()
                );
                let message = match source {
                    ConfigDirSource::Host => "Claude Code CLI is not signed in. Sign in to it in Settings → Accounts, then retry."
                        .to_string(),
                    ConfigDirSource::Linked => format!(
                        "The Claude account \"{}\" is not signed in. Sign in to it in Settings → Accounts, then retry.",
                        account.account_name
                    ),
                    ConfigDirSource::ProjectEnv => "The Claude profile set by CLAUDE_CONFIG_DIR in the project environment is not signed in. Run `claude auth login` with that CLAUDE_CONFIG_DIR, then retry."
                        .to_string(),
                };
                return Err(crate::acp::claude_accounts::signed_out_error(message));
            }
            Ok(None) => {
                log::warn!(
                    "[acp-claude] managed config rejected: the sign-in of the {} profile is unknown",
                    source.label()
                );
                return Err(STATUS_UNKNOWN.to_string());
            }
            Err(error) => {
                log::warn!("[acp-claude] managed config rejected: {error}");
                return Err(error);
            }
        }
        config.env.retain(|name, _| !strip.strips(name));
        config.env.insert(
            STRIP_CLAUDE_CREDENTIALS.to_string(),
            strip.marker().to_string(),
        );
        remove(&mut config.env, CLAUDE_CONFIG_DIR_ENV);
        if let Some(dir) = &config_dir {
            let dir = dir.to_str().ok_or_else(|| {
                log::warn!("[acp-claude] account config dir is not valid Unicode");
                "The Claude account folder path is not supported".to_string()
            })?;
            config
                .env
                .insert(CLAUDE_CONFIG_DIR_ENV.to_string(), dir.to_string());
        }
        log::info!(
            "[acp-claude] managed config uses the {} Claude profile",
            source.label()
        );
        if let Some(name) = driving {
            log::info!("[acp-claude] {name} drives auth; the launch is bound to no account");
            return Ok(ClaudeLaunchAuth::Fixed);
        }
        Ok(match source {
            ConfigDirSource::ProjectEnv => ClaudeLaunchAuth::Fixed,
            ConfigDirSource::Host | ConfigDirSource::Linked => {
                ClaudeLaunchAuth::Account(account.account_id)
            }
        })
    }

    fn prepare_api_key(
        &self,
        config: &mut AgentConfig,
        kind: InstallKind,
    ) -> Result<ClaudeLaunchAuth, String> {
        match self.credentials.get(API_KEY_ACCOUNT) {
            Ok(Some(key)) if !key.trim().is_empty() => {
                let dropped = auth_env::retain_api_key_mode_env(&mut config.env);
                if !dropped.is_empty() {
                    log::warn!(
                        "[acp-claude] API-key mode dropped client env: {}",
                        auth_env::loggable_names(&dropped)
                    );
                }
                config.env.insert(ANTHROPIC_API_KEY_ENV.to_string(), key);
                config
                    .env
                    .insert(CLAUDE_API_KEY_LAUNCH.to_string(), "1".to_string());
                log::info!("[acp-claude] managed config uses the API key ({kind:?} install)");
                Ok(ClaudeLaunchAuth::Fixed)
            }
            Ok(_) => {
                log::warn!(
                    "[acp-claude] managed config rejected: API-key mode selected but the OS keychain holds no API key"
                );
                Err(
                    "Claude API-key authentication is selected, but no API key is saved in the OS keychain."
                        .to_string(),
                )
            }
            Err(error) => {
                log::warn!("[acp-claude] managed config rejected: {error}");
                Err(error)
            }
        }
    }

    /// An npm install that lost its platform CLI runs the one on PATH, which
    /// the adapter does not look for by itself.
    fn name_fallback_cli(&self, config: &mut AgentConfig) {
        let Some(root) = self.install_root.as_deref() else {
            return;
        };
        let named = |env: &HashMap<String, String>| {
            auth_env::lookup(env, CLAUDE_CODE_EXECUTABLE_ENV)
                .is_some_and(|named| !named.trim().is_empty())
        };
        let dir = bundled::agent_dir(root);
        if named(&config.env) || bundled::npm_cli(&dir).is_some() || !bundled::npm_expects_cli(&dir)
        {
            return;
        }
        if named(&self.runtime_probe.host_env()) {
            return;
        }
        let path = crate::acp::config::runtime_resolution_path();
        let Some(cli) = bundled::resolve_cli(None, None, &path) else {
            return;
        };
        if let Some(cli) = cli.to_str() {
            log::warn!(
                "[acp-claude] the installed adapter has no Claude CLI of its own; using the one on PATH"
            );
            remove(&mut config.env, CLAUDE_CODE_EXECUTABLE_ENV);
            config
                .env
                .insert(CLAUDE_CODE_EXECUTABLE_ENV.to_string(), cli.to_string());
        }
    }
}

/// The absolute `node` of the host's PATH for an API-key launch, whatever
/// PATH the launch environment ends up with.
pub(crate) fn pinned_node(config: &AgentConfig) -> Option<String> {
    if config.command != "node"
        || config.env.get(CLAUDE_API_KEY_LAUNCH).map(String::as_str) != Some("1")
    {
        return None;
    }
    let path = crate::acp::config::runtime_resolution_path();
    let node = crate::acp::config::resolve_runtime_executable("node", &path);
    if node.is_none() {
        log::warn!("[acp-claude] no node on the host PATH for the API-key launch");
    }
    node?.to_str().map(str::to_string)
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
