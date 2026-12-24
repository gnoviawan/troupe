//! Mode switches a client asked for that the agent has not answered yet. An
//! agent may take a switch and still say that it stays in another mode. What
//! it says counts, not what was asked for.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::acp::approval_reach::mode_option_value;

/// What an agent reported of its mode since a switch was asked for. One that
/// tells it both ways may leave the option as it was, so each counts only when
/// it was sent.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ModeReports {
    pub(crate) by_mode: Option<String>,
    pub(crate) by_option: Option<String>,
}

impl ModeReports {
    pub(crate) fn all(self) -> Vec<String> {
        self.by_mode.into_iter().chain(self.by_option).collect()
    }
}

/// By session, for each switch that is not answered yet.
#[derive(Default)]
pub(crate) struct ModeSwitches(HashMap<String, ModeReports>);

impl ModeSwitches {
    pub(crate) fn begin(&mut self, session_id: &str) {
        self.0
            .insert(session_id.to_string(), ModeReports::default());
    }

    /// The agent reports `mode`.
    pub(crate) fn note(&mut self, session_id: &str, mode: &str) {
        if let Some(reported) = self.0.get_mut(session_id) {
            reported.by_mode = Some(mode.to_string());
        }
    }

    /// The agent reports its config options.
    pub(crate) fn note_options(&mut self, session_id: &str, options: &Value) {
        let Some(reported) = self.0.get_mut(session_id) else {
            return;
        };
        if let Some(mode) = mode_option_value(options) {
            reported.by_option = Some(mode.to_string());
        }
    }

    /// The same from an update as the agent sent it. Those of a sub-agent's
    /// session go no further than this.
    pub(crate) fn note_update(
        &mut self,
        session_id: &str,
        kind: &str,
        update: &Map<String, Value>,
    ) {
        match kind {
            "current_mode_update" => {
                if let Some(mode) = update.get("currentModeId").and_then(Value::as_str) {
                    self.note(session_id, mode);
                }
            }
            "config_option_update" => {
                if let Some(options) = update.get("configOptions") {
                    self.note_options(session_id, options);
                }
            }
            _ => {}
        }
    }

    /// The agent answered. Returns what it reported meanwhile.
    pub(crate) fn end(&mut self, session_id: &str) -> ModeReports {
        self.0.remove(session_id).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "mode_switches_tests.rs"]
mod tests;
