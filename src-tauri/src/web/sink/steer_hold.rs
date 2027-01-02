//! Holds a session's agent events while a steer is in flight, so the
//! `user_steer` record lands before the reply it caused.
//!
//! The agent answers `_session/steering` and then streams the text that
//! follows the steer. The SDK hands the reply to the waiting task and keeps
//! dispatching, so those chunks can be numbered before the task records
//! `user_steer`. While a hold is open, [`WsRelaySink::emit`]
//! parks the session's events here; [`SteerHold::release`] records the steer
//! (when the agent took it) and then emits the parked events in order. The
//! window is the steer's round trip. Dropping the guard releases without a
//! record, so no path leaves events parked.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;
use tracing::debug;

use super::{AcpEvent, WsRelaySink};

/// Parked events per held session. A session is held while it has an entry.
#[derive(Default)]
pub(crate) struct SteerHolds {
    held: Mutex<HashMap<String, Vec<AcpEvent>>>,
    pub(super) after: super::steer_after::SteerAfter,
}

impl SteerHolds {
    /// Park `event` when its session is held; false when it is not.
    pub(crate) fn park(&self, event: &AcpEvent) -> bool {
        let Some(sid) = event.sid.as_deref() else {
            return false;
        };
        let mut holds = self.held.lock();
        match holds.get_mut(sid) {
            Some(parked) => {
                parked.push(event.clone());
                true
            }
            None => false,
        }
    }
}

/// An open hold on one session. Release it with [`Self::release`]; dropping
/// it releases without a record.
pub struct SteerHold {
    relay: Arc<WsRelaySink>,
    sid: String,
    open: bool,
    /// The record waits for the streaming message (`steer_after.rs`).
    after: bool,
}

impl WsRelaySink {
    /// Start holding `sid`'s agent events. A second hold on a held session
    /// joins the first one's buffer (steers of one session are serialized by
    /// the client, so this does not happen in practice).
    pub fn hold_for_steer(self: &Arc<Self>, sid: &str) -> SteerHold {
        self.steer_holds
            .held
            .lock()
            .entry(sid.to_owned())
            .or_default();
        SteerHold {
            relay: Arc::clone(self),
            sid: sid.to_owned(),
            open: true,
            after: false,
        }
    }
}

impl SteerHold {
    /// Record `user_steer` (when `record` is set), then emit the parked
    /// events in the order they arrived.
    pub fn release(mut self, record: Option<Value>) {
        self.finish(record);
    }

    /// [`Self::release`] for an agent that reads a steer after its current
    /// message: the record goes after that message.
    pub fn release_after_message(mut self, record: Value) {
        self.after = true;
        self.finish(Some(record));
    }

    fn finish(&mut self, record: Option<Value>) {
        if !self.open {
            return;
        }
        self.open = false;
        let mut later = None;
        match record {
            Some(payload) if self.after => later = Some(payload),
            Some(payload) => {
                self.relay.record_user_steer(&self.sid, payload);
            }
            None => {}
        }
        // Drain in rounds with the entry still open, so an event that arrives
        // while the parked ones are emitted queues behind them; the entry goes
        // once a round finds it empty.
        let mut released = 0;
        loop {
            let parked = {
                let mut holds = self.relay.steer_holds.held.lock();
                match holds.get_mut(&self.sid) {
                    Some(parked) if !parked.is_empty() => std::mem::take(parked),
                    _ => {
                        // Still held, so nothing passes the record here.
                        if let Some(payload) = later.take() {
                            self.relay.record_steer_after(&self.sid, payload);
                        }
                        holds.remove(&self.sid);
                        break;
                    }
                }
            };
            released += parked.len();
            for event in &parked {
                if later.is_some() && self.relay.steer_after_ended_by(event) {
                    if let Some(payload) = later.take() {
                        self.relay.record_user_steer(&self.sid, payload);
                    }
                }
                self.relay.emit_unheld(event);
            }
        }
        if released > 0 {
            debug!(
                "[steer] released {released} held event(s) for session {}",
                crate::logging::redact_session_id(&self.sid)
            );
        }
    }
}

impl Drop for SteerHold {
    fn drop(&mut self) {
        self.finish(None);
    }
}
