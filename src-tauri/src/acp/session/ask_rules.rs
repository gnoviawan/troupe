//! The ask rules each session was opened with (`manager::ask_rules`).

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;

use super::background_commands::CommandState;
use super::DriverState;
use crate::acp::manager::{AskRules, BackgroundWork, ACP_SESSION_WORKING};

/// The host reopens a live session, from the moment that is admitted until it is
/// over. Someone who opens the chat does not: the host answers that itself.
pub(crate) struct HeldReopen {
    state: Arc<Mutex<DriverState>>,
    session_id: String,
    picks: Picks,
}

/// The options that were set in a session while the host reopens it, the oldest
/// first, each by its id. The agent may start the session anew without them.
#[derive(Clone, Default)]
pub(crate) struct Picks(Arc<Mutex<Vec<(String, Value)>>>);

impl Picks {
    pub(crate) fn all(&self) -> Vec<(String, Value)> {
        self.0.lock().clone()
    }
}

impl HeldReopen {
    /// Refused with [`ACP_SESSION_WORKING`] while the agent does something that
    /// a reopen would stop. What is set meanwhile goes to `picks`.
    pub(crate) fn try_new(
        state: Arc<Mutex<DriverState>>,
        session_id: String,
        picks: Picks,
    ) -> Result<Self, String> {
        {
            let mut state = state.lock();
            // The host closes the copy of an agent whose chat went to another
            // one (`handover`). A reopen would take the chat back from that.
            if state.session_root(&session_id).is_none() {
                return Err(format!("the agent no longer holds session {session_id}"));
            }
            if !state.background_work(&session_id).is_none() {
                return Err(format!("{ACP_SESSION_WORKING}: session {session_id}"));
            }
            let reopens = state.held_reopens.entry(session_id.clone()).or_default();
            reopens.push(picks.clone());
        }
        Ok(Self {
            state,
            session_id,
            picks,
        })
    }
}

impl Drop for HeldReopen {
    fn drop(&mut self) {
        let mut state = self.state.lock();
        if let Some(reopens) = state.held_reopens.get_mut(&self.session_id) {
            reopens.retain(|picks| !Arc::ptr_eq(&picks.0, &self.picks.0));
            if reopens.is_empty() {
                state.held_reopens.remove(&self.session_id);
            }
        }
    }
}

impl DriverState {
    /// The agent took `value` for the option `id`. Answers whether the host
    /// reopens the session now, which may undo that.
    pub(crate) fn note_pick(&self, session_id: &str, id: &str, value: &Value) -> bool {
        let Some(reopens) = self.held_reopens.get(session_id) else {
            return false;
        };
        for picks in reopens {
            picks.0.lock().push((id.to_string(), value.clone()));
        }
        true
    }

    pub(crate) fn set_ask_rules(&mut self, session_id: &str, rules: AskRules) {
        self.ask_rules.insert(session_id.to_string(), rules);
    }

    /// The agent is asked to reopen `session_id`, or failed to: nothing is known
    /// to hold until it has done so.
    pub(crate) fn lose_ask_rules(&mut self, session_id: &str) {
        self.ask_rules.remove(session_id);
    }

    /// The rules `session_id` holds to; none while a [`HeldReopen`] may replace
    /// them.
    pub(crate) fn ask_rules(&self, session_id: &str) -> AskRules {
        if self.held_reopens.contains_key(session_id) {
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
