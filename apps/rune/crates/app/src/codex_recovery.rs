//! Sign in from where a Codex login is missing: the picker, when the host refused to start the
//! agent for a signed-out account, and a chat whose turn or reopen failed for want of a login.
//! It opens the Accounts sign-in for the account in use, a chat's own one first, and then
//! prepares the agent again or reopens the chat.

use model::acp::types::SessionStatus;
use model::selector::PrepareError;
use model::settings::account_chip::{self as chip, CODEX_CONFIG_ID};
use model::settings::accounts::Provider;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::cancel::CodexCall;
use crate::State;
use crate::composer::Host;
use crate::settings_accounts::Target;

/// ACP `authRequired`, which the model reads the same way.
const AUTH_REQUIRED: f64 = -32000.0;

/// What says a Codex login is missing or expired. Narrower than the setup classifier: a turn's
/// error may speak of an author or a forbidden path.
const AUTH_WORDS: [&str; 17] = [
    "sign-in was cancelled",
    "acp_auth_required",
    "acp_codex_account_signed_out",
    "authentication required",
    "authentication failed",
    "requires sign-in",
    "multiple sign-in methods",
    "sign-in did not complete",
    "unauthorized",
    "unauthorised",
    "not logged in",
    "not signed in",
    "refresh token",
    "access token could not be refreshed",
    "token_expired",
    "selected workspace missing from routing discovery",
    "workspace routing requires a chatgpt account id",
];

/// The model's words for a provider's refusal, which no sign-in mends.
const REFUSALS: [&str; 3] = ["The provider's usage limit", "The provider's session limit", "The provider rejected the request"];

/// What goes on once the account is signed in.
#[derive(Clone, Debug, PartialEq)]
enum Then {
    Prepare { host: Host, config_id: String },
    Reopen(String),
}

pub struct Recovery {
    then: Then,
    project: String,
    chat: Option<String>,
    /// The account the host's refusal names.
    named: Option<String>,
    /// Set once the dialog is open.
    target: Option<Target>,
}

/// The account in `The Codex account "Work" is not signed in. …`.
fn named_account(error: &str) -> Option<&str> {
    let rest = &error[error.find("Codex account \"")? + "Codex account \"".len()..];
    rest.find("\" is not signed in").map(|end| &rest[..end])
}

pub(crate) fn is_auth_failure(error: &str, code: Option<f64>) -> bool {
    let said = error.strip_prefix("Error: ").unwrap_or(error);
    if REFUSALS.iter().any(|r| said.starts_with(r)) || error.contains("CODEX_HOME") {
        return false;
    }
    let lower = error.to_lowercase();
    code == Some(AUTH_REQUIRED) || AUTH_WORDS.iter().any(|w| lower.contains(w))
}

fn name_of(snapshot: &Value, id: &str) -> Option<String> {
    chip::find_account(snapshot, id).map(|a| a["name"].as_str().unwrap_or(id).to_owned())
}

/// The chat's own account, else the project's, else the default. The picker prepares without
/// a chat, so there the project's account wins when the refusal names it.
fn resolve(snapshot: &Value, recovery: &Recovery) -> Option<Target> {
    let mut id = chip::account_for(snapshot, &recovery.project, recovery.chat.as_deref())?;
    if matches!(recovery.then, Then::Prepare { .. })
        && let Some(named) = recovery.named.as_deref()
        && name_of(snapshot, &id).as_deref() != Some(named)
        && let Some(project) = chip::account_for(snapshot, &recovery.project, None).filter(|p| name_of(snapshot, p).as_deref() == Some(named))
    {
        id = project;
    }
    let name = name_of(snapshot, &id)?;
    Some(Target { provider: Provider::Codex, id, name })
}

impl State {
    /// A `CODEX_HOME` of the config or the project is no account of Settings.
    fn codex_home_fixed(&self, project: &str) -> bool {
        let fixed = |home: &str| model::acp::codex_auth_watch::fixes_home(Some(home));
        let config = self.session.composer.agents.iter().find(|a| a.id == CODEX_CONFIG_ID).and_then(|a| a.raw["env"]["CODEX_HOME"].as_str());
        let env = self.session.projects.store.projects.iter().find(|p| p.id == project).and_then(|p| p.client.env_vars.as_ref());
        config.is_some_and(fixed) || env.into_iter().flatten().any(|v| v.key == "CODEX_HOME" && fixed(&v.value))
    }

    fn codex_recoverable(&self, config_id: &str, project: &str) -> bool {
        config_id == CODEX_CONFIG_ID && self.session.composer.agents.iter().any(|a| a.id == config_id) && !self.codex_home_fixed(project)
    }

    /// The refusal of a signed-out account that keeps the picker from starting `config_id`.
    fn setup_refusal(&self, host: &Host, config_id: &str) -> Option<String> {
        let project = self.project_of(host).unwrap_or_default();
        if !self.codex_recoverable(config_id, &project) {
            return None;
        }
        let cwd = self.selector_ctx(host).cwd;
        let error = self.session.chat.acp.prepare_status(config_id, &cwd).error.as_ref().and_then(PrepareError::from_value)?;
        (error.is_auth() && !error.detail.contains("CODEX_HOME")).then_some(error.detail)
    }

    pub(crate) fn setup_offers_account_sign_in(&self, host: &Host, config_id: &str) -> bool {
        self.setup_refusal(host, config_id).is_some()
    }

    pub(crate) fn recover_setup_sign_in(&mut self, host: &Host, config_id: &str) {
        let Some(detail) = self.setup_refusal(host, config_id) else { return };
        let chat = match host {
            Host::Chat(id) => Some(id.clone()),
            Host::Launcher(_) | Host::Group(_) | Host::Today => None,
        };
        self.recover(Recovery {
            then: Then::Prepare { host: host.clone(), config_id: config_id.to_owned() },
            project: self.project_of(host).unwrap_or_default(),
            chat,
            named: named_account(&detail).map(str::to_owned),
            target: None,
        });
    }

    fn chat_recovery(&self, session_id: &str) -> Option<Recovery> {
        let acp = &self.session.chat.acp;
        let session = acp.sessions.get(session_id)?;
        let error = session.last_error.as_ref()?.as_deref()?;
        let signed_out = error == crate::chat_lifecycle::CODEX_SIGNED_OUT;
        if session.turn_busy() || !(signed_out || is_auth_failure(error, session.last_error_code.flatten())) {
            return None;
        }
        let launch = acp.failed_launch_record(session_id);
        let config = launch.as_ref().map(|l| l.config_id.clone()).or_else(|| self.chat_config_id(session_id))?;
        let project = launch
            .and_then(|l| l.project_id)
            .or_else(|| acp.session_project_id(session_id).map(str::to_owned))
            .or_else(|| self.project_of(&Host::Chat(session_id.to_owned())))
            .unwrap_or_default();
        self.codex_recoverable(&config, &project).then(|| Recovery {
            then: Then::Reopen(session_id.to_owned()),
            project,
            chat: Some(session_id.to_owned()),
            named: None,
            target: None,
        })
    }

    pub(crate) fn chat_offers_sign_in(&self, session_id: &str) -> bool {
        self.chat_recovery(session_id).is_some()
    }

    /// False when the chat has no account to sign in to.
    pub(crate) fn recover_chat_sign_in(&mut self, session_id: &str) -> bool {
        let Some(recovery) = self.chat_recovery(session_id) else { return false };
        self.recover(recovery);
        true
    }

    fn recover(&mut self, recovery: Recovery) {
        if self.accounts_ui.sign_in.as_ref().is_some_and(|sign| sign.running()) {
            return;
        }
        log::info!("[agent-auth] sign in to the Codex account in use");
        self.accounts_ui.codex.recovery = Some(recovery);
        if self.account_group(Provider::Codex).snapshot.is_some() {
            self.open_recovery();
        } else {
            self.call(WsRequestType::ListCodexAccounts, json!({}), CodexCall::Listed.pending());
        }
    }

    pub(crate) fn recovery_listed(&mut self, result: Result<Option<Value>, WsError>) {
        if !self.accounts_ui.codex.recovery.as_ref().is_some_and(|r| r.target.is_none()) {
            return;
        }
        match result {
            Ok(Some(snapshot)) => {
                let group = self.account_group_mut(Provider::Codex);
                group.snapshot.get_or_insert(snapshot);
                self.sync_own_account_chats();
                self.open_recovery();
            }
            other => {
                log::warn!("[agent-auth] the Codex account list could not be read");
                self.accounts_ui.codex.recovery = None;
                let why = other.err().map_or_else(|| "The host sent no account list.".to_owned(), |e| e.message);
                self.toast_error("Could not open the sign-in", &why);
            }
        }
    }

    fn open_recovery(&mut self) {
        let Some(mut recovery) = self.accounts_ui.codex.recovery.take() else { return };
        let Some(target) = self.account_group(Provider::Codex).snapshot.as_ref().and_then(|list| resolve(list, &recovery)) else {
            log::warn!("[agent-auth] no Codex account to sign in to");
            return self.open_settings(Some(crate::settings_accounts::PAGE));
        };
        self.accounts_sign_in(target.clone());
        recovery.target = Some(target);
        self.accounts_ui.codex.recovery = Some(recovery);
    }

    pub(crate) fn recovery_open(&self) -> bool {
        let target = self.accounts_ui.codex.recovery.as_ref().and_then(|r| r.target.as_ref());
        target.is_some() && self.accounts_ui.sign_in.as_ref().map(|sign| &sign.target) == target
    }

    pub(crate) fn recovery_signed_in(&mut self, target: &Target) {
        let Some(recovery) = self.accounts_ui.codex.recovery.take().filter(|r| r.target.as_ref() == Some(target)) else { return };
        self.codex_auth_signed_in(&target.id);
        match recovery.then {
            Then::Prepare { host, config_id } => {
                log::info!("[agent-auth] signed in; preparing the agent again");
                self.selector_setup_prepare(&host, &config_id, true);
            }
            Then::Reopen(id) => self.reopen_signed_in(&id),
        }
    }

    /// The chat goes on with a new process, which reads the new login. The failed prompt is
    /// not sent again: part of its turn may have run.
    fn reopen_signed_in(&mut self, id: &str) {
        let Some(status) = self.session.chat.acp.sessions.get(id).map(|s| s.status) else { return };
        log::info!("[agent-auth] signed in; reopening the chat");
        self.session.chat.reader.dismissed_error.remove(id);
        if self.session.chat.acp.is_failed_launch(id) {
            return self.retry_failed_launch(id);
        }
        if status == SessionStatus::Closed {
            self.resume_stopped_chat(id);
        } else {
            self.reload_chat(id);
        }
    }
}

#[cfg(test)]
#[path = "codex_recovery_tests.rs"]
mod tests;
