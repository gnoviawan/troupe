//! Whether a Codex CLI login change outside Troupe should restart the agent
//! (`codex-cli-auth.ts`). The first sample only records the state.

use serde_json::Value;

pub const SIGNED_OUT: &str = "Codex signed out. Sign in again to continue this chat.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthState {
    SignedIn,
    SignedOut,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// `codex logout`: mark the open chats and start them again.
    Logout,
    /// `codex login` after an auth failure: start the agent again.
    Login,
}

/// `isCodexAcpConfig`.
#[must_use]
pub fn is_codex_config(config: &Value) -> bool {
    if config.get("templateId").and_then(Value::as_str) == Some("codex-acp") {
        return true;
    }
    let id = config.get("id").and_then(Value::as_str).unwrap_or_default();
    if id == "codex-acp" || id == "acp-registry:codex-acp" {
        return true;
    }
    config
        .get("args")
        .and_then(Value::as_array)
        .is_some_and(|args| args.iter().filter_map(Value::as_str).any(is_codex_package))
}

fn is_codex_package(arg: &str) -> bool {
    if arg == "codex-acp" {
        return true;
    }
    const PACKAGES: [&str; 2] = ["@agentclientprotocol/codex-acp", "@zed-industries/codex-acp"];
    PACKAGES.iter().any(|pkg| arg == *pkg || arg.starts_with(&format!("{pkg}@")))
}

/// `codexAuthSyncDecision`.
#[must_use]
pub fn decision(previous: Option<AuthState>, next: AuthState, auth_busy: bool, has_live: bool, has_auth_error: bool) -> (Option<AuthState>, Action) {
    if next == AuthState::Unavailable || auth_busy {
        return (previous, Action::None);
    }
    if previous.is_none() || previous == Some(next) {
        return (Some(next), Action::None);
    }
    if next == AuthState::SignedOut {
        return (Some(next), if has_live { Action::Logout } else { Action::None });
    }
    if has_auth_error {
        return (Some(next), Action::Login);
    }
    (Some(next), Action::None)
}

/// A warm start to run again after a login change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restart {
    pub config_id: String,
    pub cwd: String,
    pub project_id: String,
}

/// `signedIn` on an account row: null is unavailable.
#[must_use]
pub fn auth_state(account: Option<&Value>) -> Option<AuthState> {
    let signed_in = account?.get("signedIn")?;
    if signed_in.is_null() {
        return Some(AuthState::Unavailable);
    }
    Some(if signed_in.as_bool() == Some(true) { AuthState::SignedIn } else { AuthState::SignedOut })
}
