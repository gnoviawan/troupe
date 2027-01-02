//! What the Codex login poll watches: every live agent of the managed Codex config, grouped by
//! the Account each chat runs on, and the chats a logout marked. Pure reads over the store;
//! `codex_auth` keeps the decision React's `codexAuthSyncDecision` makes.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::State;
use super::codex_auth::{Action, AuthState, Restart, SIGNED_OUT, auth_state, decision};
use super::reuse_key::parse_reuse_key;
use super::types::{Session, SessionStatus};
use crate::settings::account_chip::{self as chip, CODEX_CONFIG_ID};

/// Only the config the host manages runs on a Codex Account. A custom config that starts the
/// same adapter keeps its own login.
#[must_use]
pub fn is_managed(config_id: &str) -> bool {
    config_id == CODEX_CONFIG_ID
}

/// Whether a `CODEX_HOME` in the env fixes the home, as the host reads it: an absolute path, one
/// under `~`, or one that starts with a variable the host expands.
#[must_use]
pub fn fixes_home(value: Option<&str>) -> bool {
    let value = value.unwrap_or_default();
    if value.trim().is_empty() {
        return false;
    }
    let bytes = value.as_bytes();
    value == "~"
        || value.starts_with('$')
        || value.starts_with('%')
        || value.starts_with("~/")
        || value.starts_with("~\\")
        || value.starts_with('/')
        || value.starts_with("\\\\")
        || (bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\'))
}

/// What the app knows beside the store.
pub trait Scope {
    /// The config a chat without a reuse key runs.
    fn config_of(&self, session_id: &str) -> Option<String>;
    /// The Project a chat belongs to.
    fn project_of(&self, session_id: &str) -> Option<String>;
    /// The Project whose folder holds `cwd`.
    fn project_at(&self, cwd: &str) -> Option<String>;
    /// Whether the env of the Project fixes `CODEX_HOME`.
    fn fixed(&self, project_id: &str) -> bool;
}

/// One live managed Codex agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveAgent {
    pub agent_id: String,
    pub cwd: String,
    pub project_id: String,
    /// The chat its reuse key names.
    pub chat_id: Option<String>,
    /// It has no reuse key: adopted from the host, started by the launcher, or followed.
    pub unkeyed: bool,
    pub sessions: Vec<String>,
}

impl LiveAgent {
    /// The Account the process runs on. A process has one home, so its chats share it.
    #[must_use]
    pub fn account(&self, snapshot: &Value) -> Option<String> {
        let of = |chat: Option<&str>| chip::account_for(snapshot, &self.project_id, chat).filter(|id| !id.is_empty());
        if let Some(chat) = &self.chat_id {
            return of(Some(chat));
        }
        let each: BTreeSet<String> = self.sessions.iter().filter_map(|id| of(Some(id))).collect();
        if each.len() == 1 {
            return each.into_iter().next();
        }
        if self.unkeyed
            && let Some(own) = self.sessions.iter().find_map(|id| chip::own_chat_account(snapshot, id))
        {
            return Some(own);
        }
        of(None)
    }

    fn restart(&self) -> Restart {
        Restart { config_id: CODEX_CONFIG_ID.to_owned(), cwd: self.cwd.clone(), project_id: self.project_id.clone() }
    }
}

/// Everything that waits on one Account's login.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watched {
    pub agent_ids: Vec<String>,
    /// Open chats on those agents.
    pub session_ids: Vec<String>,
    /// Chats a logout marked.
    pub marked: Vec<String>,
    /// A warm start of one of its Projects failed for want of a login.
    pub auth_error: bool,
    pub restarts: Vec<Restart>,
}

impl Watched {
    fn restart(&mut self, restart: Restart) {
        if !restart.cwd.is_empty() && !self.restarts.contains(&restart) {
            self.restarts.push(restart);
        }
    }
}

/// What one sample means for one Account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub recorded: Option<AuthState>,
    pub action: Action,
    /// The Account is signed in and chats still carry the signed-out marker.
    pub clear_marks: bool,
}

/// [`decision`] for a watched Account. A marked chat counts as an auth error, so a login starts
/// the agent again even when no agent outlived the logout.
#[must_use]
pub fn step(previous: Option<AuthState>, next: AuthState, busy: bool, watched: &Watched) -> Step {
    let marked = !watched.marked.is_empty();
    let (recorded, action) = decision(previous, next, busy, !watched.agent_ids.is_empty(), watched.auth_error || marked);
    Step { recorded, action, clear_marks: marked && !busy && next == AuthState::SignedIn }
}

/// Copy each Account's `signedIn` from `fresh` into `held`. Returns the Accounts that changed.
/// Choices stay as `held` has them: its own list reads order those.
pub fn refresh_logins(held: &mut Value, fresh: &Value) -> Vec<String> {
    let mut changed = Vec::new();
    for row in held.get_mut("accounts").and_then(Value::as_array_mut).into_iter().flatten() {
        let Some(id) = row.get("id").and_then(Value::as_str).map(str::to_owned) else { continue };
        let Some(now) = chip::find_account(fresh, &id).and_then(|a| a.get("signedIn")) else { continue };
        // A probe that could not run says nothing new.
        if now.is_null() || row.get("signedIn") == Some(now) {
            continue;
        }
        row["signedIn"] = now.clone();
        changed.push(id);
    }
    changed
}

/// The login state of `account_id` in `snapshot`.
#[must_use]
pub fn login_of(snapshot: &Value, account_id: &str) -> Option<AuthState> {
    auth_state(chip::find_account(snapshot, account_id))
}

fn cwd_of(session: &Session) -> &str {
    session.rest.get("cwd").and_then(Value::as_str).map(str::trim).unwrap_or_default()
}

fn is_marked(session: &Session) -> bool {
    session.last_error.as_ref().and_then(Option::as_deref) == Some(SIGNED_OUT)
}

fn filled(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

impl State {
    fn codex_chat(&self, session: &Session) -> bool {
        matches!(session.status, SessionStatus::Active | SessionStatus::Initializing)
            && !self.is_ephemeral_session(&session.id)
            && !self.is_oneshot_session(&session.id)
    }

    /// Every live agent of the managed Codex config that follows an Account: keyed, detached
    /// and unkeyed ones.
    #[must_use]
    pub fn codex_live_agents(&self, scope: &impl Scope) -> Vec<LiveAgent> {
        let mut held: BTreeMap<&str, Vec<&Session>> = BTreeMap::new();
        for session in self.sessions.values().filter(|s| !s.agent_id.is_empty() && self.codex_chat(s)) {
            held.entry(session.agent_id.as_str()).or_default().push(session);
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (key, agent) in &self.config_to_live_agent {
            let Some(agent_id) = agent.as_str().filter(|id| !id.is_empty()) else { continue };
            if !seen.insert(agent_id) || self.book.stopping_agents.contains(agent_id) {
                continue;
            }
            let parsed = parse_reuse_key(key);
            let cwd = parsed.cwd.trim();
            if !is_managed(parsed.config_id) || cwd.is_empty() {
                continue;
            }
            let chats = held.get(agent_id).map(Vec::as_slice).unwrap_or_default();
            let project = filled(parsed.project_id)
                .map(str::to_owned)
                .or_else(|| chats.iter().find_map(|s| scope.project_of(&s.id)))
                .or_else(|| scope.project_at(cwd));
            let Some(project_id) = project.filter(|p| !scope.fixed(p)) else { continue };
            out.push(LiveAgent {
                agent_id: agent_id.to_owned(),
                cwd: cwd.to_owned(),
                project_id,
                chat_id: filled(parsed.chat_id).map(str::to_owned),
                unkeyed: false,
                sessions: chats.iter().map(|s| s.id.clone()).collect(),
            });
        }
        for (agent_id, chats) in held {
            if seen.contains(agent_id) || !self.agent_ready(agent_id) {
                continue;
            }
            let chats: Vec<&Session> =
                chats.into_iter().filter(|s| scope.config_of(&s.id).is_some_and(|c| is_managed(&c))).collect();
            let Some(first) = chats.first() else { continue };
            let cwd = cwd_of(first);
            let project = scope.project_of(&first.id).or_else(|| scope.project_at(cwd));
            let Some(project_id) = project.filter(|p| !scope.fixed(p)) else { continue };
            out.push(LiveAgent {
                agent_id: agent_id.to_owned(),
                cwd: cwd.to_owned(),
                project_id,
                chat_id: None,
                unkeyed: true,
                sessions: chats.iter().map(|s| s.id.clone()).collect(),
            });
        }
        out
    }

    /// Chats that carry the signed-out marker.
    pub fn codex_marked_chats(&self) -> impl Iterator<Item = &str> {
        self.sessions.values().filter(|s| is_marked(s)).map(|s| s.id.as_str())
    }

    /// Folders where a warm start of the managed Codex config failed for want of a login.
    pub fn codex_auth_errors(&self) -> impl Iterator<Item = &str> {
        self.prepare_chat_errors.iter().filter_map(|(key, error)| {
            let mut parts = key.split('\0');
            let managed = parts.next().is_some_and(is_managed);
            let auth = error.get("category").and_then(Value::as_str) == Some("auth");
            parts.next().filter(|cwd| managed && auth && !cwd.is_empty())
        })
    }

    /// What waits on each Account. `marks` holds, per marked chat, the Account and launch it
    /// had at the logout; a chat that resolves to another Account now follows that one.
    #[must_use]
    pub fn codex_watch(&self, snapshot: &Value, scope: &impl Scope, marks: &BTreeMap<String, Mark>) -> BTreeMap<String, Watched> {
        let mut out: BTreeMap<String, Watched> = BTreeMap::new();
        for agent in self.codex_live_agents(scope) {
            let Some(account) = agent.account(snapshot) else { continue };
            let watched = out.entry(account).or_default();
            watched.restart(agent.restart());
            watched.session_ids.extend(agent.sessions);
            watched.agent_ids.push(agent.agent_id);
        }
        for id in self.codex_marked_chats() {
            let mark = marks.get(id);
            let project = scope.project_of(id).or_else(|| mark.map(|m| m.restart.project_id.clone()));
            let account = match &project {
                Some(project) => chip::account_for(snapshot, project, Some(id)),
                None => mark.map(|m| m.account_id.clone()),
            };
            let Some(account) = account.filter(|a| !a.is_empty()) else { continue };
            let watched = out.entry(account).or_default();
            watched.marked.push(id.to_owned());
            if let Some(mark) = mark {
                watched.restart(mark.restart.clone());
            }
        }
        for cwd in self.codex_auth_errors() {
            let known = marks.values().find(|m| m.restart.cwd == cwd).map(|m| m.restart.project_id.clone());
            let Some(project_id) = known.or_else(|| scope.project_at(cwd)).filter(|p| !scope.fixed(p)) else { continue };
            let Some(account) = chip::account_for(snapshot, &project_id, None).filter(|a| !a.is_empty()) else { continue };
            let watched = out.entry(account).or_default();
            watched.auth_error = true;
            watched.restart(Restart { config_id: CODEX_CONFIG_ID.to_owned(), cwd: cwd.to_owned(), project_id });
        }
        out
    }

    /// Mark the chats of a logged-out Account and return what to remember of them.
    pub fn codex_mark_signed_out(&mut self, account_id: &str, agents: &[LiveAgent], watched: &Watched) -> Vec<(String, Mark)> {
        let mut marks = Vec::new();
        for agent in agents.iter().filter(|a| watched.agent_ids.contains(&a.agent_id)) {
            for id in &agent.sessions {
                if let Some(session) = self.sessions.get_mut(id) {
                    session.last_error = Some(Some(SIGNED_OUT.to_owned()));
                    session.last_error_code = Some(None);
                    session.last_error_data = None;
                    marks.push((id.clone(), Mark { account_id: account_id.to_owned(), restart: agent.restart() }));
                }
            }
        }
        marks
    }

    /// Take the signed-out marker off `chats`. Another error stays.
    pub fn codex_clear_marks(&mut self, chats: &[String]) {
        for id in chats {
            if let Some(session) = self.sessions.get_mut(id).filter(|s| is_marked(s)) {
                session.last_error = Some(None);
            }
        }
    }

    /// Whether a sign-in runs on one of `agents`.
    #[must_use]
    pub fn codex_sign_in_pending(&self, agents: &[String]) -> bool {
        self.is_any_agent_auth_in_flight() || agents.iter().any(|id| self.pending_sign_in.contains_key(id))
    }
}

/// A chat a logout marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub account_id: String,
    pub restart: Restart,
}

#[cfg(test)]
#[path = "codex_auth_watch_tests.rs"]
mod tests;
