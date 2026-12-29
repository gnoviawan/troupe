//! What native sub-agents and their chat write to each other: whose work a
//! sub-agent does from then on, and the replies that its card shows.

use parking_lot::Mutex;
use serde_json::{json, Map, Value};

use super::native_subagents::SessionRoute;
use crate::acp::session::DriverState;
use crate::acp::subagents::{bounded_id, SUBAGENT_META_KEY};

/// The tool with which Claude writes to a sub-agent.
const SEND_MESSAGE_TOOL: &str = "SendMessage";

/// RFD `session_message`. Only a child's message to its own parent (the
/// launch reply, or a hand-back report) reaches the chat, as the content of
/// the child's card. Of a prompt to a child only its sender counts, for whom
/// the child works then. Each linked message comes as two views; only the
/// recipient's view is content.
pub(super) fn rfd_message(
    state: &Mutex<DriverState>,
    view: &str,
    update: &Map<String, Value>,
) -> SessionRoute {
    note_sender(&mut state.lock(), view, update);
    let recipient = bounded_id(update.get("recipientSessionId"));
    let content = update.get("content").and_then(Value::as_array);
    let (Some(recipient), Some(content)) = (recipient, content) else {
        log::warn!("[acp] session_message has no usable recipientSessionId or content; dropped");
        return SessionRoute::Claimed(Vec::new());
    };
    let sender_route = bounded_id(update.get("senderSessionId"))
        .and_then(|sender| state.lock().subagent_route(sender));
    let Some(route) =
        sender_route.filter(|route| recipient == view && route.parent_session_id == recipient)
    else {
        return SessionRoute::Claimed(Vec::new());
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
