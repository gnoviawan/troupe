//! Sessions of OpenCode chats: a session OpenCode lost, and what a delete of a stopped chat
//! does in OpenCode. Nothing here acts until the host marks an agent or the app asks.

use std::collections::BTreeMap;

use serde_json::Value;

use super::history_install::resume_misses_session;
use super::host_error::HostError;
use super::types::SessionStatus;
use super::{Effect, State};

/// How the id of the trace starts that marks a chat continued in a new session.
pub(super) const HANDOFF_TRACE: &str = "info:handoff-";

/// What the next delete of each stopped chat does with its OpenCode session: true deletes it.
pub(crate) type DeleteChoices = BTreeMap<String, bool>;

/// Whether a failed resume says that OpenCode lacks the session. OpenCode looks a session up
/// the same way for `session/load`, so that would fail too.
pub(super) fn lacks_session(capabilities: &Value, error: &HostError) -> bool {
    super::opencode::capability(capabilities).is_some()
        && (resume_misses_session(error) || error.message.starts_with("ACP_RESOURCE_NOT_FOUND: "))
}

impl State {
    /// Whether `session_id` is a chat of OpenCode that does not run here. `config` is the
    /// agent config it was saved with.
    #[must_use]
    pub fn stopped_opencode_chat(&self, session_id: &str, config: Option<&str>) -> bool {
        if super::launch_failed::is_launch_placeholder(session_id) || self.book.ephemeral_sessions.contains(session_id) {
            return false;
        }
        let session = self.sessions.get(session_id);
        if session.is_some_and(|s| matches!(s.status, SessionStatus::Active | SessionStatus::Initializing)) {
            return false;
        }
        let known = session.and_then(|s| self.agents.get(&s.agent_id)?.get("capabilities")).filter(|caps| caps.is_object());
        match known {
            Some(caps) => super::opencode::capability(caps).is_some(),
            None => config.is_some_and(|config| self.opencode_config(config)),
        }
    }

    /// The user's choice for the delete of `session_id` that follows. With `true` the delete
    /// asks for [`Effect::DeleteAgentSession`], which the app marks for the host.
    pub fn choose_opencode_delete(&mut self, session_id: &str, delete: bool) {
        self.book.history.opencode_deletes.insert(session_id.to_owned(), delete);
    }

    /// Whether the [`Effect::DeleteAgentSession`] out for `session_id` is for a stopped chat.
    #[must_use]
    pub fn deletes_stored_opencode(&self, session_id: &str) -> bool {
        self.book.history.opencode_deletes.get(session_id) == Some(&true)
    }

    /// The first step of a delete the user chose for. False when there was no choice.
    pub(super) fn chosen_opencode_delete(&mut self, session_id: &str, agent_id: Option<&str>, fx: &mut Vec<Effect>) -> bool {
        let choices = &mut self.book.history.opencode_deletes;
        let Some(&delete) = choices.get(session_id) else { return false };
        let session_id = session_id.to_owned();
        if delete {
            fx.push(Effect::info("acp.opencode", format!("[acp-opencode] deleting the OpenCode session of stopped chat {session_id}")));
            fx.push(Effect::DeleteAgentSession { agent_id: agent_id.unwrap_or_default().to_owned(), session_id });
        } else {
            choices.remove(&session_id);
            fx.push(Effect::DeleteSessionPayload { session_id });
        }
        true
    }

    pub(super) fn end_opencode_delete(&mut self, session_id: &str) {
        self.book.history.opencode_deletes.remove(session_id);
    }
}

#[cfg(test)]
#[path = "opencode_sessions_tests.rs"]
mod tests;
