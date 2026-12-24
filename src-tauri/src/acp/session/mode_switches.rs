//! Mode switches a client asked for that the agent has not answered yet. An
//! agent may take a switch and still say that it stays in another mode. What
//! it says counts, not what was asked for.

use std::collections::HashMap;

/// By session, the mode the agent reported since the switch was asked for.
#[derive(Default)]
pub(crate) struct ModeSwitches(HashMap<String, Option<String>>);

impl ModeSwitches {
    pub(crate) fn begin(&mut self, session_id: &str) {
        self.0.insert(session_id.to_string(), None);
    }

    /// The agent reports `mode`.
    pub(crate) fn note(&mut self, session_id: &str, mode: &str) {
        if let Some(reported) = self.0.get_mut(session_id) {
            *reported = Some(mode.to_string());
        }
    }

    /// The agent answered. Returns the mode it reported meanwhile.
    pub(crate) fn end(&mut self, session_id: &str) -> Option<String> {
        self.0.remove(session_id).flatten()
    }
}

#[cfg(test)]
#[path = "mode_switches_tests.rs"]
mod tests;
