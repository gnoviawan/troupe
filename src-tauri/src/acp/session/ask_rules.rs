//! The ask rules each session was opened with (`manager::ask_rules`).

use super::background_commands::CommandState;
use super::DriverState;
use crate::acp::manager::{AskRules, BackgroundWork};

impl DriverState {
    pub(crate) fn set_ask_rules(&mut self, session_id: &str, rules: AskRules) {
        self.ask_rules.insert(session_id.to_string(), rules);
    }

    /// The agent is asked to reopen `session_id`: nothing is known to hold until
    /// it has done so.
    pub(crate) fn lose_ask_rules(&mut self, session_id: &str) {
        self.ask_rules.remove(session_id);
    }

    /// The rules `session_id` holds to; none while a reopen of it is on its way,
    /// which may replace them.
    pub(crate) fn ask_rules(&self, session_id: &str) -> AskRules {
        if self.reopen_reservations.contains_key(session_id) {
            return AskRules::None;
        }
        self.ask_rules.get(session_id).copied().unwrap_or_default()
    }

    /// What the agent of `session_id` does that ends with its session. A
    /// command that ended stays listed until the next turn.
    pub(crate) fn background_work(&self, session_id: &str) -> BackgroundWork {
        let commands = self.background_commands.list(session_id).into_iter();
        let running = commands.filter(|command| command.state == CommandState::Running);
        BackgroundWork {
            commands: running.map(|command| command.title).collect(),
            sub_agent: self.subagents.runs_in_chat(session_id),
            unprompted: self.unprompted.is_working(session_id),
        }
    }
}
