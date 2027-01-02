//! What the app adds to a reopen for the Accounts of Claude, Codex and Antigravity chats.
//! Nothing here acts until the app asks, so the recorded vectors replay unchanged.
//!
//! - A reopen waits for the account list before it starts an agent (`readReuseScope`).
//! - A reopen remembers that the agent no longer has the session (`resumeMissesSession`).
//! - A chat that could not resume on its new Account continues in a new session.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::history::{OpenId, SOURCE};
use super::history_install::resume_misses_session;
use super::host_error::HostError;
use super::reuse_key::{agent_reuse_key, parse_reuse_key};
use super::switch_run::{SwitchPending, SwitchRequest};
use super::types::Object;
use super::{Effect, Event, State};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AccountScope {
    /// Configs whose account list the app has not read yet.
    unread: BTreeSet<String>,
    /// Configs whose account list could not be read: each of their chats gets an agent of its
    /// own, so the host still starts it on the chat's Account (`reuseScopeFor`).
    unreadable: BTreeSet<String>,
    /// Reopens waiting for that list, with their config.
    waiting: BTreeMap<OpenId, String>,
    /// Reopens that waited once and go on whatever the list says.
    released: BTreeSet<OpenId>,
    /// Chats whose last reopen found no session on the agent.
    missed: BTreeSet<String>,
    /// Chats that continue in a new session after such a miss.
    handoffs: BTreeSet<String>,
}

/// Whether a failed reopen says the agent lacks the session. The host also answers
/// `not_found` for an agent process that is gone, which says nothing about the session.
fn misses_session(error: &HostError) -> bool {
    let message = error.message.to_lowercase();
    if message.starts_with("unknown agent") || message.contains("persisted session not found") {
        return false;
    }
    resume_misses_session(error) || error.message.starts_with("ACP_RESOURCE_NOT_FOUND: ")
}

impl State {
    /// Reopens of chats on these configs wait before they start an agent.
    pub fn await_account_lists(&mut self, configs: BTreeSet<String>) {
        self.book.history.accounts.unread = configs;
    }

    pub fn unreadable_account_lists(&mut self, configs: BTreeSet<String>) {
        self.book.history.accounts.unreadable = configs;
    }

    /// The chat id the agent that reopens `session_id` on `config` is keyed to.
    pub(super) fn reopen_scope(&self, config: &str, session_id: &str) -> Option<String> {
        (self.book.own_account_chats.contains(session_id) || self.book.history.accounts.unreadable.contains(config))
            .then(|| session_id.to_owned())
    }

    /// The configs reopens wait for now.
    #[must_use]
    pub fn awaited_account_lists(&self) -> BTreeSet<String> {
        let book = &self.book.history;
        book.accounts.waiting.iter().filter(|(id, _)| book.opens.contains_key(id)).map(|(_, c)| c.clone()).collect()
    }

    /// The reopens that waited for `config`'s list go on with these events.
    pub fn release_account_wait(&mut self, config: &str) -> Vec<Event> {
        let scope = &mut self.book.history.accounts;
        scope.unread.remove(config);
        let ids: Vec<OpenId> = scope.waiting.iter().filter(|(_, c)| *c == config).map(|(id, _)| *id).collect();
        for id in &ids {
            scope.waiting.remove(id);
            scope.released.insert(*id);
        }
        ids.into_iter().map(Event::AgentConfigsRead).collect()
    }

    /// True when the reopen `id` must wait for the account list of `config`.
    pub(super) fn hold_for_accounts(&mut self, id: OpenId, session_id: &str, config: &str, fx: &mut Vec<Effect>) -> bool {
        let scope = &mut self.book.history.accounts;
        scope.missed.remove(session_id);
        if scope.released.remove(&id) || !scope.unread.contains(config) {
            return false;
        }
        scope.waiting.insert(id, config.to_owned());
        fx.push(Effect::info(SOURCE, format!("Reopen of session {session_id} waits for the account list of {config}")));
        true
    }

    pub(super) fn note_reopen_failure(&mut self, session_id: &str, error: &HostError) {
        let missed = &mut self.book.history.accounts.missed;
        if misses_session(error) {
            missed.insert(session_id.to_owned());
        } else {
            missed.remove(session_id);
        }
    }

    #[must_use]
    pub fn missed_session(&self, session_id: &str) -> bool {
        self.book.history.accounts.missed.contains(session_id)
    }

    /// Whether the chat's last reopen failed because the agent lacks the session. Answers once.
    pub fn take_missed_session(&mut self, session_id: &str) -> bool {
        self.book.history.accounts.missed.remove(session_id)
    }

    /// The event that continues `session_id` in a new session of the same config, from a
    /// summary of the conversation (`continueInNewSession`). `own` keeps the new agent on the
    /// chat's own Account; `notice` goes out after the summary.
    pub fn account_handoff(&mut self, session_id: &str, config: &str, own: bool, notice: Option<&str>) -> Event {
        self.book.history.accounts.handoffs.insert(session_id.to_owned());
        let blocks: Vec<Value> = notice.map(|text| json!({ "type": "text", "text": text })).into_iter().collect();
        let pending = SwitchPending {
            pending_text: None,
            wire_blocks: Some(blocks.clone()),
            display_blocks: Some(blocks),
            account_chat_id: own.then(|| session_id.to_owned()),
        };
        Event::SwitchAgent(SwitchRequest(session_id.to_owned(), config.to_owned(), Some(pending), 0))
    }

    /// Whether `session_id` is continuing in a new session for its Account.
    #[must_use]
    pub fn in_account_handoff(&self, session_id: &str) -> bool {
        self.book.history.accounts.handoffs.contains(session_id)
    }

    /// The new session a finished handoff of `session_id` continues in.
    pub fn end_account_handoff(&mut self, session_id: &str) -> Option<String> {
        self.book.history.accounts.handoffs.remove(session_id);
        self.book.switch.live_sources.iter().find(|(_, (from, _))| from == session_id).map(|(to, _)| to.clone())
    }

    /// `moveChatAgentKey`: the agent keyed to chat `from` is chat `to`'s now.
    pub fn move_chat_agent_key(&mut self, config: &str, from: &str, to: &str) {
        let moved: Vec<(String, String)> = self
            .config_to_live_agent
            .keys()
            .filter_map(|key| {
                let parsed = parse_reuse_key(key);
                (parsed.config_id == config && parsed.chat_id == Some(from) && parsed.detached_agent_id.is_none())
                    .then(|| (key.clone(), agent_reuse_key(config, parsed.cwd, parsed.project_id, Some(to))))
            })
            .collect();
        for (old, new) in moved {
            if let Some(agent) = self.config_to_live_agent.shift_remove(&old) {
                self.config_to_live_agent.insert(new, agent);
            }
        }
        self.book.own_account_chats.insert(to.to_owned());
    }

    /// The projects' env the next spawns merge under the agent's own. Only `{ id, envVars }`
    /// is read, so a spawn that names no project stays outside every project.
    pub fn set_project_envs(&mut self, projects: Vec<Value>) {
        self.book.projects = projects;
    }

    /// The two halves of the env a spawn of `config` in `project` merged: the agent's own and
    /// the project's. `None` when the project adds nothing.
    #[must_use]
    pub fn spawn_env_split(&self, config: &str, project: &str) -> Option<(Object, Object)> {
        let stored = super::spawn_env::find_stored_agent_config(&self.agent_configs, config)?;
        let found = super::spawn_env::resolve_spawn_project(&self.book.projects, "", Some(project))?;
        let project_env = super::spawn_env::resolve_agent_spawn_env(found.get("envVars"), None);
        if project_env.is_empty() {
            return None;
        }
        let own = stored
            .get("env")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(_, v)| v.is_string())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Some((own, project_env))
    }

    /// The env a spawn of `config` in `project` gets, when the project adds any.
    #[must_use]
    pub fn merged_spawn_env(&self, config: &str, project: &str) -> Option<Object> {
        let stored = super::spawn_env::find_stored_agent_config(&self.agent_configs, config)?;
        let found = super::spawn_env::resolve_spawn_project(&self.book.projects, "", Some(project))?;
        let vars = found.get("envVars");
        if super::spawn_env::resolve_agent_spawn_env(vars, None).is_empty() {
            return None;
        }
        Some(super::spawn_env::resolve_agent_spawn_env(vars, stored.get("env")))
    }
}

#[cfg(test)]
#[path = "account_scope_tests.rs"]
mod tests;
