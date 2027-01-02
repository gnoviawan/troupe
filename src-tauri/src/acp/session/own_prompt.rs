//! Tells an agent's live copy of the prompt from other words of a person.
//!
//! The host writes and records each prompt itself, so a copy would show it
//! twice, and a reload would make it part of the answer. But a person can also
//! write to the same session in another client, and some agents send that as a
//! user message too, during a turn or between turns. Nobody else tells the
//! host about it, so only a whole text of the prompt counts as its copy: a
//! Crew prompt is long enough to hold a short "ok" by chance.

use agent_client_protocol::v1::schema::{ContentBlock, SessionUpdate};

use super::DriverState;
use crate::acp::host_mcp::contract::without_notes;

impl DriverState {
    /// Record what the turn just admitted by [`Self::try_begin_turn`] asks.
    pub(crate) fn set_active_prompt(&mut self, session_id: &str, content: &[ContentBlock]) {
        if let Some(turn) = self.active_turns.get_mut(session_id) {
            turn.prompt = content
                .iter()
                .filter_map(text)
                .map(str::to_string)
                .collect();
        }
    }

    /// Whether `update` repeats a text of the active turn's prompt, or the note
    /// that went along with it (`briefings`), which can also stand behind that
    /// text. The task of a sub-agent, which has a parent call, never does.
    pub(crate) fn is_copy_of_prompt(&self, session_id: &str, update: &SessionUpdate) -> bool {
        let SessionUpdate::UserMessageChunk(chunk) = update else {
            return false;
        };
        let (Some(turn), Some(copy)) = (self.active_turns.get(session_id), text(&chunk.content))
        else {
            return false;
        };
        let words = without_notes(copy);
        let words = words.trim();
        let is_note = words.is_empty() && !copy.is_empty();
        crate::acp::client::chunk_parent_tool_call_id(chunk).is_none()
            && (is_note || turn.prompt.iter().any(|part| part == words))
    }
}

/// The text of a block, without the space around it.
fn text(block: &ContentBlock) -> Option<&str> {
    match block {
        ContentBlock::Text(text) => Some(text.text.trim()),
        _ => None,
    }
}
