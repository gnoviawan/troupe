//! What an RFD `session_message` says besides a child's reply: the task its
//! parent gave it, and the links between two views of one message.

use parking_lot::Mutex;
use serde_json::{Map, Value};

use super::native_subagents::{change, SessionRoute};
use crate::acp::session::DriverState;
use crate::acp::subagents::{bounded_id, native};

/// Whether a `session_message` without a body is well formed: a patch that
/// only links two views of a message (`senderMessageId`,
/// `recipientMessageId`), or a message whose body the agent withholds. Codex
/// sends both, the second for a task it encrypted.
pub(super) fn is_bodiless(update: &Map<String, Value>) -> bool {
    let named = |key: &str| bounded_id(update.get(key)).is_some();
    update.get("content").is_none_or(Value::is_null)
        && named("messageId")
        && [
            "senderMessageId",
            "recipientMessageId",
            "recipientSessionId",
        ]
        .into_iter()
        .any(named)
}

/// Keep the first message from a parent to its child as the child's prompt.
/// Either view counts: Codex may send only one of them. `None` when the
/// message is no such thing.
pub(super) fn note_prompt(
    state: &Mutex<DriverState>,
    view: &str,
    update: &Map<String, Value>,
    recipient: &str,
    content: &[Value],
) -> Option<SessionRoute> {
    let mut state = state.lock();
    let route = state.subagent_route(recipient)?;
    let parent = route.parent_session_id.as_str();
    let from_parent = match update.get("senderSessionId") {
        Some(sender) if !sender.is_null() => {
            bounded_id(Some(sender)) == Some(parent) && (view == parent || view == recipient)
        }
        // Codex names no sender for what an older child received.
        _ => view == recipient,
    };
    if !from_parent {
        return None;
    }
    let record = state
        .subagent_records()
        .record(&route.root_session_id, &route.dispatch_id)?;
    if record.prompt.is_some() {
        return Some(SessionRoute::Claimed(Vec::new()));
    }
    let routed = change(&mut state, recipient, |record| {
        native::note_prompt(record, content);
    });
    if matches!(&routed, SessionRoute::Claimed(updates) if !updates.is_empty()) {
        log::debug!(
            "[acp] native subagent {} got its prompt",
            crate::logging::redact_session_id(recipient)
        );
    }
    Some(routed)
}
