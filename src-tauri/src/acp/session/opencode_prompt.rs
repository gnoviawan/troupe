//! What the driver decides about prompts and steers for OpenCode.

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};

use super::DriverState;
use crate::acp::host_mcp::contract::{note, Told};
use crate::acp::vendor::opencode::{leads_with_command, CONTEXT_META};

#[derive(Default)]
pub(crate) struct Prompt {}

/// `DriverState::brief_prompt` for OpenCode. The adapter sends the note
/// only when the session has not read that text, so it is always the whole
/// note. A command behind Troupe's context counts as a command.
pub(super) fn brief(told: Told, content: &mut Vec<ContentBlock>, cards: bool) -> Option<Told> {
    let blocks = content.iter().filter_map(|block| match block {
        ContentBlock::Text(text) => {
            let marked = text
                .meta
                .as_ref()
                .and_then(|meta| meta.get(CONTEXT_META))
                .is_some_and(|mark| !mark.is_null() && mark.as_bool() != Some(false));
            Some((text.text.as_str(), marked))
        }
        _ => None,
    });
    if leads_with_command(blocks) {
        return None;
    }
    note(told, cards)?;
    content.push(ContentBlock::Text(TextContent::new(note(
        Told::Nothing,
        cards,
    )?)));
    Some(Told::Contract { cards })
}

impl DriverState {
    /// Whether a steer may join the work OpenCode does outside a prompt
    /// turn. OpenCode itself says whether that work still runs.
    pub(crate) fn opencode_steers_unprompted(&mut self, session_id: &str) -> bool {
        self.opencode.on()
            && !self.active_turns.contains_key(session_id)
            && !self.replay_windows.contains_key(session_id)
            && !self.reopen_reservations.contains_key(session_id)
            && !self.closing.contains_key(session_id)
            && self.unprompted.is_working(session_id)
    }
}

#[cfg(test)]
#[path = "opencode_prompt_tests.rs"]
mod tests;
