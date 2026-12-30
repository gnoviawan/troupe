//! Whether a Codex CLI login change outside Troupe should restart the agent
//! (`codex-cli-auth.ts`). The first sample only records the state.

use serde_json::Value;

use super::reuse_key::parse_reuse_key;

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

/// An absolute `CODEX_HOME` is that account's own home, so the CLI poll skips it.
#[must_use]
pub fn absolute_home(value: Option<&str>) -> bool {
    let trimmed = value.map(str::trim).unwrap_or_default();
    if trimmed.is_empty() || trimmed.starts_with('~') {
        return false;
    }
    trimmed.starts_with('/')
        || trimmed.starts_with("\\\\")
        || trimmed.chars().nth(1) == Some(':') && trimmed.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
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

/// One account's live Codex agents that follow the CLI home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub agent_ids: Vec<String>,
    pub session_ids: Vec<String>,
    pub restarts: Vec<Restart>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restart {
    pub config_id: String,
    pub cwd: String,
    pub project_id: String,
}

/// Group live agents by the account the snapshot names for their project.
/// `homes` is `CODEX_HOME` for a config id or a project id (`project:<id>`).
#[must_use]
pub fn groups(
    live: &[(String, String)],
    sessions: &[(String, String)],
    snapshot: &Value,
    is_codex: impl Fn(&str) -> bool,
    homes: impl Fn(&str) -> Option<String>,
) -> Vec<(String, Group)> {
    let mut out: Vec<(String, Group)> = Vec::new();
    for (key, agent_id) in live {
        let parsed = parse_reuse_key(key);
        if parsed.detached_agent_id.is_some() || !is_codex(parsed.config_id) {
            continue;
        }
        let cwd = parsed.cwd.trim();
        if cwd.is_empty() {
            continue;
        }
        let project_id = parsed.project_id.filter(|id| !id.is_empty()).unwrap_or("");
        if project_id.is_empty() {
            continue;
        }
        if absolute_home(homes(parsed.config_id).as_deref()) || absolute_home(homes(&format!("project:{project_id}")).as_deref()) {
            continue;
        }
        let account = snapshot
            .get("projectAccounts")
            .and_then(|m| m.get(project_id))
            .and_then(Value::as_str)
            .or_else(|| snapshot.get("defaultAccountId").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        if account.is_empty() {
            continue;
        }
        let group = out.iter_mut().find(|(id, _)| id == &account);
        let restart = Restart { config_id: parsed.config_id.to_owned(), cwd: cwd.to_owned(), project_id: project_id.to_owned() };
        match group {
            Some((_, group)) => {
                group.agent_ids.push(agent_id.clone());
                group.restarts.push(restart);
            }
            None => out.push((
                account,
                Group { agent_ids: vec![agent_id.clone()], session_ids: Vec::new(), restarts: vec![restart] },
            )),
        }
    }
    for (session_id, agent_id) in sessions {
        if let Some((_, group)) = out.iter_mut().find(|(_, group)| group.agent_ids.iter().any(|id| id == agent_id)) {
            group.session_ids.push(session_id.clone());
        }
    }
    out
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
