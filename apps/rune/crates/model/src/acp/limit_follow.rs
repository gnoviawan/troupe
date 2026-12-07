//! A chat the host moved at its Account's limit (`limit-actions.ts`' `followAgent` and
//! `keyFollowedAgent`): the chat points at the agent the host started once that agent shows
//! connected here, its stale limit clears, and (once the account list read after the move
//! arrived) the new agent takes the chat's or the Project's reuse key so a reopen finds it, not
//! the replaced one.

use serde_json::{Value, json};

use super::State;
use super::reuse_key::agent_reuse_key;
use super::types::SessionStatus;

/// What a follow did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    Followed,
    /// The chat still runs the replaced agent, but the new one has not connected here yet.
    Waiting,
    /// The chat is closed, or moved elsewhere first.
    Stale,
}

impl State {
    /// `followAgent`: the chat points at the host's new agent once that agent shows connected
    /// here, its stale limit clears, and a key of the chat's own moves to the new agent.
    pub fn follow_limit_agent(&mut self, session_id: &str, from_agent: Option<&str>, new_agent: &str, config_id: &str) -> Follow {
        let Some(session) = self.sessions.get(session_id) else { return Follow::Stale };
        if session.status == SessionStatus::Closed || from_agent.is_none_or(|from| session.agent_id != from) {
            return Follow::Stale;
        }
        if self.agent_status.get(new_agent).and_then(Value::as_str) != Some("connected") {
            return Follow::Waiting;
        }
        let from = session.agent_id.clone();
        let cwd = session.rest.get("cwd").and_then(Value::as_str).unwrap_or_default().to_owned();
        let project = session.rest.get("projectId").and_then(Value::as_str).filter(|p| !p.is_empty()).map(str::to_owned);
        if let Some(usage) = self.session_usage.get_mut(session_id) {
            usage.rate_limit = None;
        }
        // The chat keeps a key of its own when the replaced agent had one.
        let chat_key = agent_reuse_key(config_id, &cwd, project.as_deref(), Some(session_id));
        if self.config_to_live_agent.get(&chat_key).and_then(Value::as_str) == Some(from.as_str()) {
            self.config_to_live_agent.insert(chat_key, json!(new_agent));
        }
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.agent_id = new_agent.to_owned();
            session.status = SessionStatus::Active;
        }
        Follow::Followed
    }

    /// `keyFollowedAgent`, for a `switched` move once the account list read after it arrived
    /// (`own`: the chat now runs an Account of its own): the new agent takes the chat's or the
    /// Project's reuse key, so a reopen finds it. Returns `false` (and keys nothing) when the
    /// chat no longer runs that agent.
    pub fn key_limit_agent(&mut self, session_id: &str, new_agent: &str, config_id: &str, own: bool) -> bool {
        let Some(session) = self.sessions.get(session_id).filter(|s| s.agent_id == new_agent) else { return false };
        let cwd = session.rest.get("cwd").and_then(Value::as_str).unwrap_or_default().to_owned();
        let project = session.rest.get("projectId").and_then(Value::as_str).filter(|p| !p.is_empty()).map(str::to_owned);
        if !own && let Some(project) = &project {
            // The Project's launch is renewed: the old process is never reused.
            self.renew_agent_credentials(config_id, project);
        }
        // A later Project account change must retire this agent like any other.
        self.record_current_launch(new_agent, config_id, &cwd, project.as_deref());
        let key = agent_reuse_key(config_id, &cwd, project.as_deref(), own.then_some(session_id));
        self.config_to_live_agent.insert(key, json!(new_agent));
        true
    }

    /// A turn or a pending request still holds the chat, past what a limit switch stops anyway:
    /// background subagents and commands run on the same exhausted Account
    /// (`waitUntilIdle(…, ignoreBackground)`).
    #[must_use]
    pub fn limit_switch_blocked(&self, session_id: &str) -> bool {
        let turn = self.sessions.get(session_id).is_some_and(super::types::Session::turn_busy);
        turn || self.switch_blocked_besides_turn(session_id).is_some_and(|r| !super::switch::background_block(r))
    }
}

#[cfg(test)]
#[path = "limit_follow_tests.rs"]
mod tests;
