//! The tokens a `prompt_complete` recorded go on the last reply of its turn.

use super::MaterializedChatMessage;
use crate::acp::opencode_turn::TurnUsage;
use crate::acp::session_persistence::PersistedEventRecord;

pub(super) fn attach(messages: &mut [MaterializedChatMessage], record: &PersistedEventRecord) {
    if record.type_ != "prompt_complete" {
        return;
    }
    let Some(usage) = TurnUsage::of_event(&record.payload) else {
        return;
    };
    let reply = messages
        .iter_mut()
        .rev()
        .take_while(|m| m.turn_usage.is_none() && (m.role != "user" || m.steered))
        .find(|m| m.role == "agent");
    if let Some(reply) = reply {
        reply.turn_usage = Some(usage);
    }
}
