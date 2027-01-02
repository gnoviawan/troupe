//! A prompt the agent refused because it had lost the chat's session, as Claude Agent ACP does
//! after its Claude Code process died. The host let go of the session and says so with
//! [`LOST_CODE`]. Nothing of the prompt ran, so the chat reopens and gets it once more, under
//! the same bubble.

use serde_json::Value;

use super::super::history::OpenWaiter;
use super::super::queries::last_own_user_prompt;
use super::super::types::SessionStatus;
use super::super::{Effect, Env, State};
use super::{Kind, Restart, RetryWire};

/// The host's code for such a refusal (`lost_session.rs` of the host).
pub(crate) const LOST_CODE: &str = "ACP_SESSION_LOST";

const SOURCE: &str = "acp.lostSession";
/// What the agent says of a session it lost, as the host reads it.
const NOT_FOUND: f64 = -32002.0;
const LOST_TEXTS: [&str; 2] = ["The Claude Agent session has ended", "Session not found"];

impl State {
    /// Reopen `session_id`, which `agent_id` lost, and send `wire` again. False when that is not
    /// to be done: the caller then reports the failure as any other.
    pub(crate) fn recover_lost_session(
        &mut self,
        session_id: &str,
        agent_id: &str,
        bubble: &str,
        wire: Vec<Value>,
        env: &Env<'_>,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let Some(session) = self.sessions.get(session_id) else { return false };
        // The chat moved on, or someone else reopens it.
        if session.agent_id != agent_id
            || self.book.restarts.runs.contains_key(session_id)
            || self.book.history.opening(session_id)
            || self.book.ephemeral_sessions.contains(session_id)
        {
            return false;
        }
        let last = self.messages.get(session_id).and_then(|messages| last_own_user_prompt(messages));
        let Some(display) = last.filter(|last| last.id == bubble).map(|last| last.blocks.clone()) else {
            return false;
        };
        fx.push(Effect::info(SOURCE, format!("The agent lost session {session_id}; reopening it to send the prompt again")));
        self.forget_prompt_turn(session_id);
        let id = self.begin_restart(session_id, Kind::Recover, env);
        self.set_retry_prompt(session_id, Some(RetryWire { display, wire }));
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.status = SessionStatus::Closed;
            session.active_turn = false;
            session.open_turn_id = None;
            session.last_error = Some(None);
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
        self.suppress_queue_flush.insert(session_id.to_owned(), Value::Bool(true));
        // The agent's process lives on: the chat may go back to it.
        self.open_history_for(session_id.to_owned(), None, OpenWaiter::Restart(id), fx);
        true
    }

    /// The blocks of a prompt to `session_id` that goes again after a recovery, or may: the host
    /// can close the lost session before it answers the prompt `sent`. Their files must stay.
    pub(crate) fn blocks_to_recover<'a>(&'a self, session_id: &str, sent: impl Iterator<Item = &'a [Value]>) -> Vec<Value> {
        if let Some(run) = self.book.restarts.runs.get(session_id).filter(|run| run.kind == Kind::Recover) {
            return run.wire.iter().flat_map(|wire| wire.wire.clone()).collect();
        }
        let Some(session) = self.sessions.get(session_id) else { return Vec::new() };
        let error = session.last_error.as_ref().and_then(Option::as_deref).unwrap_or_default();
        if session.last_error_code == Some(Some(NOT_FOUND)) || LOST_TEXTS.iter().any(|text| error.contains(text)) {
            return sent.flatten().cloned().collect();
        }
        Vec::new()
    }

    /// The reopen of a recovery ended.
    pub(super) fn recovered(&mut self, session_id: &str, run: Restart, failed: Option<String>, env: &mut Env<'_>, fx: &mut Vec<Effect>) {
        let live = self.sessions.get(session_id).is_some_and(|s| s.status == SessionStatus::Active && !s.turn_busy());
        let went_on = run.superseded
            || self.book.restarts.continued.contains(session_id)
            || (self.sessions.contains_key(session_id) && !self.restore_failed_prompt(session_id, &run.shown));
        match (failed, run.wire) {
            (None, Some(RetryWire { display, wire })) if live && !went_on => {
                self.resend_last_prompt(session_id, wire, display, env, fx);
            }
            (failed, _) => {
                let why = failed.unwrap_or_else(|| "the chat is not ready or went on elsewhere".into());
                fx.push(Effect::warn(SOURCE, format!("Could not recover session {session_id}: {why}")));
                fx.push(Effect::Toast { level: "error".into(), message: "Could not send your message. Try again.".into(), detail: None });
            }
        }
        self.suppress_queue_flush.remove(session_id);
        self.flush_next_queued_prompt(session_id, env, fx);
    }
}

#[cfg(test)]
#[path = "lost_session_tests.rs"]
mod tests;
