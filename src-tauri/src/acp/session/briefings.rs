//! What the agent was told about Troupe, per session (`host_mcp::contract`).

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};

use super::DriverState;
use crate::acp::host_mcp::contract::{note, Told};

impl DriverState {
    /// The session was opened. One that is opened again where it is keeps what
    /// its agent knew.
    pub(crate) fn note_opened(&mut self, session_id: &str, told: Told) {
        self.told.entry(session_id.to_string()).or_insert(told);
    }

    /// The agent took the prompt. Its session may have been closed meanwhile.
    pub(crate) fn note_heard(&mut self, session_id: &str, told: Told) {
        if let Some(known) = self.told.get_mut(session_id) {
            *known = told;
        }
    }

    /// Add what the agent has yet to hear to a prompt. It goes after the user's
    /// words, which agents make their own title from. Returns what the agent
    /// knows once it took the prompt.
    pub(crate) fn brief_prompt(
        &self,
        session_id: &str,
        content: &mut Vec<ContentBlock>,
        cards: bool,
    ) -> Option<Told> {
        let told = *self.told.get(session_id)?;
        if self.opencode.on() {
            return super::opencode_prompt::brief(told, content, cards);
        }
        // A command ends at the end of the prompt, so the note would become an
        // argument of it.
        if is_command(content) {
            return None;
        }
        let note = note(told, cards)?;
        content.push(ContentBlock::Text(TextContent::new(note)));
        Some(Told::Contract { cards })
    }
}

fn is_command(content: &[ContentBlock]) -> bool {
    content
        .iter()
        .find_map(|block| match block {
            ContentBlock::Text(text) => Some(text.text.trim_start().starts_with('/')),
            _ => None,
        })
        .unwrap_or(false)
}

#[cfg(test)]
#[path = "briefings_tests.rs"]
mod tests;
