//! What native sub-agents and their chat write to each other: whose work a
//! sub-agent does from then on, the task on its record, and the replies that
//! its card shows.

use parking_lot::Mutex;
use serde_json::{json, Map, Value};

use super::{change, SessionRoute};
use crate::acp::session::DriverState;
use crate::acp::subagents::{bounded_id, native_prompt, SUBAGENT_META_KEY};

/// The tool with which Claude writes to a sub-agent.
const SEND_MESSAGE_TOOL: &str = "SendMessage";

/// RFD `session_message`. Its sender is who the recipient works for from then
/// on. A child's message to its own parent (the launch
/// reply, or a hand-back report) reaches the chat as the content of the
/// child's card. The first message a parent sends its child is the task on
/// the child's record; later ones are dropped. Each linked message comes as
/// two views; only the recipient's view counts. For Codex either view gives
/// the task, as it may send only the sender's.
pub(super) fn rfd_message(
    state: &Mutex<DriverState>,
    view: &str,
    update: &Map<String, Value>,
) -> SessionRoute {
    note_sender(&mut state.lock(), view, update);
    let recipient = bounded_id(update.get("recipientSessionId"));
    let content = update.get("content").and_then(Value::as_array);
    let (Some(recipient), Some(content)) = (recipient, content) else {
        if is_bodiless(update) {
            log::debug!("[acp] session_message without content; ignored");
            return SessionRoute::Claimed(Vec::new());
        }
        log::warn!("[acp] session_message has no usable recipientSessionId or content; dropped");
        return SessionRoute::Claimed(Vec::new());
    };
    let sender = bounded_id(update.get("senderSessionId"));
    if recipient != view {
        return match sender {
            Some(sender) if sender == view && state.lock().session_ext_caps().codex => {
                task(state, Some(sender), recipient, content)
            }
            _ => SessionRoute::Claimed(Vec::new()),
        };
    }
    let sender_route = sender.and_then(|sender| state.lock().subagent_route(sender));
    let Some(route) = sender_route.filter(|route| route.parent_session_id == recipient) else {
        return task(state, sender, recipient, content);
    };
    let content: Vec<Value> = content
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .map(|block| json!({ "type": "content", "content": block }))
        .collect();
    if content.is_empty() {
        return SessionRoute::Claimed(Vec::new());
    }
    let mut update = json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": route.dispatch_id,
        "content": content,
    });
    // The record marks the reply as the subagent's result, which history keeps.
    if let Some(record) = state
        .lock()
        .subagent_records()
        .record(&route.root_session_id, &route.dispatch_id)
    {
        update["_meta"] = json!({ SUBAGENT_META_KEY: record.meta_value() });
    }
    SessionRoute::Claimed(vec![json!({
        "sessionId": route.root_session_id,
        "update": update,
    })])
}

/// Whether a `session_message` without a body is well formed: a patch that
/// only links two views of a message, or a message whose body the agent
/// withholds. Codex sends both, the second for a task it encrypted.
fn is_bodiless(update: &Map<String, Value>) -> bool {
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

/// A message to `child` from its parent, or from a sender the agent does not
/// name.
fn task(
    state: &Mutex<DriverState>,
    sender: Option<&str>,
    child: &str,
    content: &[Value],
) -> SessionRoute {
    let dropped = SessionRoute::Claimed(Vec::new());
    let mut state = state.lock();
    let Some(route) = state.subagent_route(child) else {
        return dropped;
    };
    if route.seeded || sender.is_some_and(|sender| sender != route.parent_session_id) {
        return dropped;
    }
    let open = state
        .subagent_records()
        .record(&route.root_session_id, &route.dispatch_id)
        .is_some_and(|record| record.prompt.is_none());
    if !open {
        return dropped;
    }
    let Some(prompt) = native_prompt::prompt_of(content) else {
        log::debug!(
            "[acp] native subagent {} got a message without text; no task kept",
            crate::logging::redact_session_id(child)
        );
        return dropped;
    };
    log::info!(
        "[acp] native subagent {} keeps its first message as its task",
        crate::logging::redact_session_id(child)
    );
    change(&mut state, child, |record| {
        native_prompt::keep_first_prompt(record, prompt);
    })
}

/// Whose work the one does that a message goes to, when the host does not know
/// that one anybody inside the agent. Either view tells, and the
/// sender's own one comes first. One that Codex sends later, only to link the
/// two, names no recipient: that is the session it comes on.
fn note_sender(state: &mut DriverState, view: &str, update: &Map<String, Value>) {
    let Some(sender) = bounded_id(update.get("senderSessionId")) else {
        return;
    };
    let named = bounded_id(update.get("recipientSessionId"));
    let recipient = named.or_else(|| (view != sender).then_some(view));
    if recipient.is_some_and(|recipient| !state.subagent_message(recipient, sender, true)) {
        state.subagent_message_to_someone(sender);
    }
}

/// Claude's adapter sends no `session_message` to a sub-agent that is at work
/// and reads the text there. It shows the call that sent it, once that is done,
/// and links the sub-agent when the call names it by its id.
pub(super) fn note_message_call(
    state: &mut DriverState,
    sender: &str,
    update: &Map<String, Value>,
) {
    let tool = update
        .get("_meta")
        .and_then(|meta| meta.get("claudeCode")?.get("toolName")?.as_str());
    let status = update.get("status").and_then(Value::as_str);
    if tool != Some(SEND_MESSAGE_TOOL) || status != Some("completed") {
        return;
    }
    let content = update.get("content").and_then(Value::as_array);
    let linked = content.into_iter().flatten().filter_map(|block| {
        let is_link = block.get("type").and_then(Value::as_str) == Some("session");
        bounded_id(block.get("sessionId").filter(|_| is_link))
    });
    let mut is_known = false;
    for to in linked {
        is_known |= state.subagent_message(to, sender, false);
    }
    if !is_known {
        state.subagent_message_to_someone(sender);
    }
}

#[cfg(test)]
#[path = "native_subagent_messages_tests.rs"]
mod tests;
