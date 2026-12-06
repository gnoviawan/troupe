//! Which chats an agent is driving Computer Use for and which of them the user stopped
//! (`stores/comu-control-store.ts`). Fed by the host's `comu_session_active` and
//! `comu_stop_changed` events, each with a per-session `seq`: an older event than the last
//! one applied is dropped, so a late frame cannot undo a newer state.

use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComuControl {
    active: BTreeMap<String, bool>,
    stopped: BTreeMap<String, bool>,
    active_seqs: BTreeMap<String, u64>,
    stop_seqs: BTreeMap<String, u64>,
}

fn apply(flags: &mut BTreeMap<String, bool>, seqs: &mut BTreeMap<String, u64>, session_id: &str, on: bool, seq: Option<u64>) -> bool {
    if let Some(seq) = seq {
        if seqs.get(session_id).copied().unwrap_or(0) > seq {
            return false;
        }
        seqs.insert(session_id.to_owned(), seq);
    }
    let was = flags.get(session_id).copied().unwrap_or(false);
    if on {
        flags.insert(session_id.to_owned(), true);
    } else {
        flags.remove(session_id);
    }
    was != on
}

impl ComuControl {
    /// `setActive`; whether the shown state changed.
    pub fn set_active(&mut self, session_id: &str, active: bool, seq: Option<u64>) -> bool {
        apply(&mut self.active, &mut self.active_seqs, session_id, active, seq)
    }

    /// `setStopped`; whether the shown state changed.
    pub fn set_stopped(&mut self, session_id: &str, stopped: bool, seq: Option<u64>) -> bool {
        apply(&mut self.stopped, &mut self.stop_seqs, session_id, stopped, seq)
    }

    /// One `comu_session_active` or `comu_stop_changed` payload; whether it changed anything.
    /// A payload with no session id is ignored.
    pub fn on_event(&mut self, kind: &str, payload: &serde_json::Value) -> bool {
        let Some(session_id) = payload.get("sessionId").and_then(serde_json::Value::as_str).filter(|id| !id.is_empty()) else {
            return false;
        };
        let seq = payload.get("seq").and_then(serde_json::Value::as_u64);
        match kind {
            "comu_session_active" => self.set_active(session_id, payload.get("active") == Some(&serde_json::Value::Bool(true)), seq),
            "comu_stop_changed" => self.set_stopped(session_id, payload.get("stopped") == Some(&serde_json::Value::Bool(true)), seq),
            _ => false,
        }
    }

    /// `installSessionState`: the `comuState` a (re)subscribe or snapshot reply carries
    /// (`{ active, stopped, seq }`). Each flag applies when its seq is not newer than the
    /// reply's; whether anything changed.
    pub fn install(&mut self, session_id: &str, state: &serde_json::Value) -> bool {
        let Some(seq) = state.get("seq").and_then(serde_json::Value::as_u64) else {
            return false;
        };
        let flag = |key: &str| state.get(key) == Some(&serde_json::Value::Bool(true));
        let mut changed = false;
        if seq >= self.active_seqs.get(session_id).copied().unwrap_or(0) {
            changed |= apply(&mut self.active, &mut self.active_seqs, session_id, flag("active"), Some(seq));
        }
        if seq >= self.stop_seqs.get(session_id).copied().unwrap_or(0) {
            changed |= apply(&mut self.stopped, &mut self.stop_seqs, session_id, flag("stopped"), Some(seq));
        }
        changed
    }

    /// `useSessionDrivesComu`.
    #[must_use]
    pub fn drives(&self, session_id: &str) -> bool {
        self.active.get(session_id).copied().unwrap_or(false)
    }

    /// `useSessionComuStopped`.
    #[must_use]
    pub fn stopped(&self, session_id: &str) -> bool {
        self.stopped.get(session_id).copied().unwrap_or(false)
    }
}

#[cfg(test)]
#[path = "comu_control_tests.rs"]
mod tests;
