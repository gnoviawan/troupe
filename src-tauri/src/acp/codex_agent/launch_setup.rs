//! Steps around the Account gate of a Codex launch: the managed install,
//! fixed homes that need no stored login, provider overrides and hook trust.

use std::path::Path;

use serde_json::{json, Map, Value};

use super::app_server::{self, ProbeTarget};
use super::install::{self, CodexInstalls};
use super::launch_env::{LaunchEnv, CODEX_CONFIG_ENV};
use super::{bundled_cli, CodexAgentService, CodexLaunchAuth};
use crate::acp::codex_accounts::hook_trust;
use crate::acp::config::AgentConfig;

/// First adapter version known to pass `hooks` of `CODEX_CONFIG` to
/// `codex app-server` at startup.
const HOOK_OVERRIDES_SINCE: (u64, u64, u64) = (2, 5, 0);

/// What the system probe asks `codex app-server` before a launch. Test
/// probes keep the defaults, which start nothing.
#[async_trait::async_trait]
pub(crate) trait LaunchProbe: Send + Sync {
    /// `requiresOpenaiAuth` of `account/read`.
    async fn requires_openai_auth(
        &self,
        _home: &Path,
        _codex_bin: Option<&str>,
        _project_path: Option<&str>,
        _overrides: &[String],
    ) -> Option<bool> {
        None
    }

    /// The replies of `config/read` and `hooks/list`.
    async fn hook_state(
        &self,
        _home: &Path,
        _codex_bin: Option<&str>,
        _project_path: Option<&str>,
    ) -> Option<(Value, Value)> {
        None
    }
}

pub(super) struct SystemLaunchProbe;

#[async_trait::async_trait]
impl LaunchProbe for SystemLaunchProbe {
    async fn requires_openai_auth(
        &self,
        home: &Path,
        codex_bin: Option<&str>,
        project_path: Option<&str>,
        overrides: &[String],
    ) -> Option<bool> {
        let target = ProbeTarget {
            home,
            codex_bin,
            project_path,
        };
        let reply = app_server::request(
            &target,
            overrides,
            "account/read",
            json!({ "refreshToken": false }),
        )
        .await?;
        reply.get("requiresOpenaiAuth")?.as_bool()
    }

    async fn hook_state(
        &self,
        home: &Path,
        codex_bin: Option<&str>,
        project_path: Option<&str>,
    ) -> Option<(Value, Value)> {
        let target = ProbeTarget {
            home,
            codex_bin,
            project_path,
        };
        let calls = vec![
            ("config/read", json!({ "includeLayers": true })),
            ("hooks/list", json!({ "cwds": [home.to_str()?] })),
        ];
        let mut replies = app_server::requests(&target, &[], calls).await?.into_iter();
        Some((replies.next()?, replies.next()?))
    }
}

impl CodexAgentService {
    pub(super) fn with_system_setup(mut self, state_dir: Option<&Path>) -> Self {
        self.launch_probe = Some(std::sync::Arc::new(SystemLaunchProbe));
        if let Some(state_dir) = state_dir {
            let installs = CodexInstalls::system(state_dir);
            bundled_cli::register(&installs);
            self.installs = Some(installs);
        }
        self
    }

    /// Install codex-acp when needed and point `config` at it. Runs before
    /// the login probe, which can then use the bundled Codex.
    pub(super) async fn use_managed_install(&self, config: &mut AgentConfig, env: &LaunchEnv) {
        if let Some(installs) = &self.installs {
            installs.prepare_launch(config, env.project_path()).await;
        }
    }

    /// Give a terminal login a Codex CLI on a host that has none yet.
    pub(super) fn ensure_cli_for_login(&self) {
        let Some(installs) = &self.installs else {
            return;
        };
        if !bundled_cli::cli_missing(installs) {
            return;
        }
        eprintln!("Codex CLI not found. Installing the Codex that comes with codex-acp...");
        let installed = tokio::runtime::Runtime::new()
            .map(|runtime| runtime.block_on(installs.install_catalog_version()))
            .unwrap_or(false);
        if !installed {
            eprintln!(
                "Could not install Codex. Check that npm is installed and the network works."
            );
        }
    }

    /// Whether a fixed project home authenticates without a stored login: the
    /// project set `DEFAULT_AUTH_REQUEST`, or the home uses a model provider
    /// that needs no OpenAI login. Such a launch keeps the credentials the
    /// project configured.
    pub(super) async fn self_authenticated(
        &self,
        home: &Path,
        env: &LaunchEnv,
        signed_in: bool,
    ) -> bool {
        if env.has_default_auth_request() {
            log::info!("[acp-codex] the project env sets DEFAULT_AUTH_REQUEST for its CODEX_HOME");
            return true;
        }
        let Some(probe) = &self.launch_probe else {
            return false;
        };
        let provider = env.provider();
        // A signed-in home starts anyway. Ask Codex only when a provider can
        // be configured.
        if signed_in && provider.is_none() && !mentions_provider(home) {
            return false;
        }
        let overrides = provider
            .map(|provider| provider.app_server_args())
            .unwrap_or_default();
        let required = probe
            .requires_openai_auth(home, env.codex_path(), env.project_path(), &overrides)
            .await;
        if required == Some(false) {
            log::info!(
                "[acp-codex] the project env CODEX_HOME uses a provider without OpenAI login"
            );
            return true;
        }
        false
    }

    /// Pass the hook trust of the shared home to a launch on a linked Account.
    pub(super) async fn carry_hook_trust(
        &self,
        config: &mut AgentConfig,
        account: &Path,
        env: &LaunchEnv,
    ) {
        let (Some(probe), Some(store)) = (&self.launch_probe, &self.profile_store) else {
            return;
        };
        let shared = store.shared_dir();
        if !hook_trust::may_have_state(shared) || !hook_trust::shares_config(shared, account) {
            return;
        }
        if !install::launch_version(config).is_some_and(|v| v >= HOOK_OVERRIDES_SINCE) {
            log::info!("[acp-codex] hook trust not carried: unknown or old codex-acp version");
            return;
        }
        let mut overrides = match env.effective(CODEX_CONFIG_ENV) {
            None => Map::new(),
            Some(_) => match env.codex_config() {
                Some(overrides) => overrides,
                None => return,
            },
        };
        let Some((read, hooks)) = probe
            .hook_state(account, env.codex_path(), env.project_path())
            .await
        else {
            log::warn!("[acp-codex] hook trust not carried: Codex did not report it");
            return;
        };
        let carried = hook_trust::carried_state(shared, account, &read, &hooks);
        let count = carried.len();
        if count == 0 {
            return;
        }
        if !hook_trust::merge_into_config(&mut overrides, carried) {
            log::info!("[acp-codex] hook trust not carried: CODEX_CONFIG has its own hooks form");
            return;
        }
        config.env.insert(
            CODEX_CONFIG_ENV.to_string(),
            escape_references(&Value::Object(overrides).to_string()),
        );
        log::info!("[acp-codex] carried {count} hook trust entries to the account");
    }
}

/// `Fixed` when the env selects another model provider: its usage is not the
/// Account's.
pub(super) fn classify(auth: CodexLaunchAuth, env: &LaunchEnv) -> CodexLaunchAuth {
    match auth {
        CodexLaunchAuth::Account(_) if env.overrides_provider() => {
            log::info!("[acp-codex] the launch env overrides the model provider; usage is not attributed to an account");
            CodexLaunchAuth::Fixed
        }
        other => other,
    }
}

fn mentions_provider(home: &Path) -> bool {
    std::fs::read_to_string(home.join("config.toml"))
        .is_ok_and(|text| text.contains("model_provider"))
}

/// Write `$` and `%` as JSON escapes. The spawn path expands references in
/// every env value, and this value is already expanded. In JSON text both
/// characters occur only inside strings.
fn escape_references(json: &str) -> String {
    json.replace('$', "\\u0024").replace('%', "\\u0025")
}

#[cfg(test)]
#[path = "launch_setup_tests.rs"]
mod tests;
