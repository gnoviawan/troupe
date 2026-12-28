//! Mode switches a client asked for that the agent has not answered yet. An
//! agent may take a switch and still say that it stays in another mode. What
//! it says counts, not what was asked for.
//!
//! Also the modes and options of each session as its agent reports them now.
//! The record of a chat has them too, a moment later; a session that is not
//! recorded has them only here.

use std::collections::HashMap;

use agent_client_protocol::schema::v1::{SessionConfigOption, SessionModeState};
use serde_json::{json, Map, Value};

use crate::acp::approval_reach::{is_mode_id, mode_option_value, value_text};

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

/// The modes and options of a session, each as its agent reports them.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ReportedControls {
    pub(crate) modes: Option<Value>,
    pub(crate) options: Option<Value>,
}

impl ReportedControls {
    /// As the agent answered when it opened the session.
    pub(crate) fn opened(
        modes: Option<&SessionModeState>,
        options: Option<&[SessionConfigOption]>,
    ) -> Self {
        Self {
            modes: modes.map(|modes| json!(modes)),
            options: options.map(|options| json!(options)),
        }
    }

    fn set_mode(&mut self, mode: &str) {
        let modes = self.modes.get_or_insert_with(|| json!({}));
        modes["currentModeId"] = json!(mode);
    }

    /// The agent took `value` for the option `id` and did not send its options.
    pub(crate) fn set_option(&mut self, id: &str, value: &Value) {
        let options = self.options.get_or_insert_with(|| json!([]));
        let Some(options) = options.as_array_mut() else {
            return;
        };
        match options.iter_mut().find(|option| option["id"] == id) {
            Some(option) => option["currentValue"] = value.clone(),
            None => options.push(json!({ "id": id, "currentValue": value })),
        }
    }
}

struct OpenSwitch {
    id: u64,
    session_id: String,
    reported: ModeReports,
    /// The agent sent its options meanwhile.
    told_options: bool,
}

/// The switches that are not answered yet. A session may have several: a
/// client can set an option while the host sets the mode.
#[derive(Default)]
pub(crate) struct ModeSwitches {
    last_id: u64,
    open: Vec<OpenSwitch>,
    /// By session id.
    followed: HashMap<String, ReportedControls>,
}

impl ModeSwitches {
    /// The id is for [`Self::end`].
    pub(crate) fn begin(&mut self, session_id: &str) -> u64 {
        self.last_id += 1;
        self.open.push(OpenSwitch {
            id: self.last_id,
            session_id: session_id.to_string(),
            reported: ModeReports::default(),
            told_options: false,
        });
        self.last_id
    }

    /// Keep what the agent reports of `session_id` from here on. It opened that
    /// session with `controls`.
    pub(crate) fn follow(&mut self, session_id: &str, controls: ReportedControls) {
        self.followed.insert(session_id.to_string(), controls);
    }

    /// The session is closed.
    pub(crate) fn forget(&mut self, session_id: &str) {
        self.followed.remove(session_id);
    }

    /// What the agent reports of a session that is followed.
    pub(crate) fn controls_of(&self, session_id: &str) -> Option<ReportedControls> {
        self.followed.get(session_id).cloned()
    }

    /// The reports of the open switches that were asked for before the switch
    /// `id`.
    fn reports_before(
        &mut self,
        id: u64,
        session_id: &str,
    ) -> impl Iterator<Item = &mut ModeReports> {
        let session_id = session_id.to_string();
        let open = self.open.iter_mut();
        open.filter(move |switch| switch.id < id && switch.session_id == session_id)
            .map(|switch| &mut switch.reported)
    }

    /// The agent reports `mode`.
    pub(crate) fn note(&mut self, session_id: &str, mode: &str) {
        if let Some(controls) = self.followed.get_mut(session_id) {
            controls.set_mode(mode);
        }
        for reported in self.reports_before(u64::MAX, session_id) {
            reported.by_mode = Some(mode.to_string());
        }
    }

    /// The agent reports its config options.
    pub(crate) fn note_options(&mut self, session_id: &str, options: &Value) {
        self.keep_options(session_id, options);
        let mode = mode_option_value(options);
        for switch in &mut self.open {
            if switch.session_id == session_id {
                switch.told_options = true;
                if let Some(mode) = mode {
                    switch.reported.by_option = Some(mode.to_string());
                }
            }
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

    fn keep_options(&mut self, session_id: &str, options: &Value) {
        if let Some(controls) = self.followed.get_mut(session_id) {
            controls.options = Some(options.clone());
        }
    }

    /// The agent answered the switch `id`. Returns what it reported meanwhile.
    pub(crate) fn end(&mut self, id: u64) -> ModeReports {
        self.close(id).0
    }

    /// [`Self::end`], and whether the agent sent its options meanwhile.
    fn close(&mut self, id: u64) -> (ModeReports, bool) {
        let at = self.open.iter().position(|switch| switch.id == id);
        at.map(|at| self.open.swap_remove(at))
            .map(|switch| (switch.reported, switch.told_options))
            .unwrap_or_default()
    }

    /// The agent took the switch `id` to `mode`, or to the one it reported
    /// meanwhile, in either way. Returns what [`Self::end`] does.
    ///
    /// The mode in an answer counts as a report for the switches that were
    /// asked for earlier and are still open: this one came after them. It says
    /// nothing about a later one, which the agent had not done yet.
    pub(crate) fn took_mode(&mut self, id: u64, session_id: &str, mode: &str) -> ModeReports {
        let reported = self.end(id);
        let told = reported.by_mode.as_deref();
        if let Some(controls) = self.followed.get_mut(session_id) {
            controls.set_mode(told.or(reported.by_option.as_deref()).unwrap_or(mode));
        }
        let mode = told.unwrap_or(mode);
        for earlier in self.reports_before(id, session_id) {
            earlier.by_mode = Some(mode.to_string());
        }
        reported
    }

    /// The same for the switch of an option, answered with all `options`.
    pub(crate) fn took_options(
        &mut self,
        id: u64,
        session_id: &str,
        options: &Value,
    ) -> ModeReports {
        let reported = self.end(id);
        self.keep_options(session_id, options);
        if let Some(mode) = mode_option_value(options) {
            for earlier in self.reports_before(id, session_id) {
                earlier.by_option = Some(mode.to_string());
            }
        }
        reported
    }

    /// The same for the switch of `option` to `value`, answered without the
    /// options.
    pub(crate) fn took_option(
        &mut self,
        id: u64,
        session_id: &str,
        option: &str,
        value: &Value,
    ) -> ModeReports {
        let (reported, told_options) = self.close(id);
        // What it told of its options stands.
        if told_options {
            return reported;
        }
        if let Some(controls) = self.followed.get_mut(session_id) {
            controls.set_option(option, value);
        }
        if is_mode_id(option) {
            for earlier in self.reports_before(id, session_id) {
                earlier.by_option = Some(value_text(value).to_string());
            }
        }
        reported
    }
}

#[cfg(test)]
#[path = "mode_switches_tests.rs"]
mod tests;
