//! Work OpenCode does outside a prompt turn, such as a reply after background work.

use serde_json::Value;

use crate::acp::types::{Object, SessionStatus};
use crate::acp::{Effect, State};

/// How the id of the trace starts that the host records before such work.
const FOLLOW_UP: &str = "troupe-trace:info:followup-";

/// Whether `call` marks where work outside a turn began. Only the host's OpenCode adapter
/// writes this mark, so it needs no live agent and holds for reopened history.
#[must_use]
pub fn is_follow_up(call: &Object) -> bool {
    let Some(mut id) = call.get("toolCallId").and_then(Value::as_str) else { return false };
    while let Some(spliced) = id.strip_prefix(crate::acp::splice::SPLICE_PREFIX) {
        let Some((_, rest)) = spliced.split_once(':') else { return false };
        id = rest;
    }
    id.starts_with(FOLLOW_UP)
}

impl State {
    /// Whether OpenCode works in this chat outside a prompt turn.
    #[must_use]
    pub fn opencode_working(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|s| {
            s.agent_working == Some(true) && !matches!(s.status, SessionStatus::Closed | SessionStatus::Error)
        }) && self.is_opencode(session_id)
    }

    /// Work outside a turn ended: its replies are final, as at a turn end.
    pub(crate) fn end_opencode_work(&mut self, session_id: &str, fx: &mut Vec<Effect>) {
        if !self.is_opencode(session_id) {
            return;
        }
        crate::acp::turn::finalize_streaming(self.messages.get_mut(session_id));
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.opencode_notice = None;
        }
        fx.push(Effect::info("acp-opencode", format!("Work outside a turn ended in session {session_id}")));
    }
}

#[cfg(test)]
#[path = "opencode_turns_tests.rs"]
mod tests;
