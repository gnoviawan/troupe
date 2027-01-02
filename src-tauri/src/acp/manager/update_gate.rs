//! What the pinned protocol schema can read but the clients cannot show. An
//! older schema failed to parse these, so they never left the host.

use agent_client_protocol::v1::schema::{SessionUpdate, ToolCallContent, ToolCallUpdateFields};

/// `update` as the clients know it, or `None` for a kind they have no view for.
pub(super) fn for_clients(mut update: SessionUpdate) -> Option<SessionUpdate> {
    match &mut update {
        SessionUpdate::ToolCall(call) => {
            call.name = None;
            call.content.retain(has_view);
        }
        SessionUpdate::ToolCallUpdate(call) => strip_tool_fields(&mut call.fields),
        SessionUpdate::UserMessageChunk(_)
        | SessionUpdate::AgentMessageChunk(_)
        | SessionUpdate::AgentThoughtChunk(_)
        | SessionUpdate::Plan(_)
        | SessionUpdate::AvailableCommandsUpdate(_)
        | SessionUpdate::CurrentModeUpdate(_)
        | SessionUpdate::ConfigOptionUpdate(_)
        | SessionUpdate::SessionInfoUpdate(_)
        | SessionUpdate::UsageUpdate(_) => {}
        _ => return None,
    }
    Some(update)
}

/// The same for the tool call of a permission request.
pub(super) fn strip_tool_fields(fields: &mut ToolCallUpdateFields) {
    fields.name = None;
    if let Some(content) = &mut fields.content {
        content.retain(has_view);
    }
}

fn has_view(content: &ToolCallContent) -> bool {
    matches!(
        content,
        ToolCallContent::Content(_) | ToolCallContent::Diff(_) | ToolCallContent::Terminal(_)
    )
}

#[cfg(test)]
#[path = "update_gate_tests.rs"]
mod tests;
