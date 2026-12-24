//! The ask rules each session was opened with (`manager::ask_rules`).

use super::DriverState;
use crate::acp::manager::AskRules;

impl DriverState {
    pub(crate) fn set_ask_rules(&mut self, session_id: &str, rules: AskRules) {
        self.ask_rules.insert(session_id.to_string(), rules);
    }

    pub(crate) fn ask_rules(&self, session_id: &str) -> AskRules {
        self.ask_rules.get(session_id).copied().unwrap_or_default()
    }

    /// Whether the agent of `session_id` does something that ends with its
    /// session: a command or a sub-agent it left running, or work of its own.
    pub(crate) fn works_in_background(&self, session_id: &str) -> bool {
        self.unprompted.is_working(session_id)
            || !self.background_commands.list(session_id).is_empty()
            || self.subagents.runs_in_chat(session_id)
    }
}
