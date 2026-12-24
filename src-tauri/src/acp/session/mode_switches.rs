//! Mode switches a client asked for that the agent has not answered yet. An
//! agent may take a switch and still say that it stays in another mode. What
//! it says counts, not what was asked for.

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

struct OpenSwitch {
    id: u64,
    session_id: String,
    reported: ModeReports,
}

/// The switches that are not answered yet. A session may have several: a
/// client can set an option while the host sets the mode.
#[derive(Default)]
pub(crate) struct ModeSwitches {
    last_id: u64,
    open: Vec<OpenSwitch>,
}

impl ModeSwitches {
    /// The id is for [`Self::end`].
    pub(crate) fn begin(&mut self, session_id: &str) -> u64 {
        self.last_id += 1;
        self.open.push(OpenSwitch {
            id: self.last_id,
            session_id: session_id.to_string(),
            reported: ModeReports::default(),
        });
        self.last_id
    }

    fn reports_of(&mut self, session_id: &str) -> impl Iterator<Item = &mut ModeReports> {
        let session_id = session_id.to_string();
        let open = self.open.iter_mut();
        open.filter(move |switch| switch.session_id == session_id)
            .map(|switch| &mut switch.reported)
    }

    /// The agent reports `mode`.
    pub(crate) fn note(&mut self, session_id: &str, mode: &str) {
        for reported in self.reports_of(session_id) {
            reported.by_mode = Some(mode.to_string());
        }
    }

    /// The agent reports its config options.
    pub(crate) fn note_options(&mut self, session_id: &str, options: &Value) {
        let Some(mode) = mode_option_value(options) else {
            return;
        };
        for reported in self.reports_of(session_id) {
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

    /// The agent answered the switch `id`. Returns what it reported meanwhile.
    pub(crate) fn end(&mut self, id: u64) -> ModeReports {
        let at = self.open.iter().position(|switch| switch.id == id);
        at.map(|at| self.open.swap_remove(at).reported)
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "mode_switches_tests.rs"]
mod tests;
