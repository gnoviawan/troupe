//! Which turn each chat runs, from the events of every agent. A member whose
//! chat gets free is what a queued turn waits for.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use parking_lot::Mutex;
use serde_json::Value;

use super::engine::RoomsEngine;
use crate::acp::events;
use crate::web::sink::{AcpEvent, EventSink};

/// Built before the agent manager, which takes it as a sink, and attached
/// once the engine is there.
#[derive(Default)]
pub struct RoomsSink {
    /// The running turn's id by chat; `None` for a turn without one.
    running: Mutex<HashMap<String, Option<String>>>,
    /// How many times a member's chat got free.
    freed: AtomicU64,
    engine: OnceLock<Weak<RoomsEngine>>,
}

impl RoomsSink {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(super) fn attach(&self, engine: &Arc<RoomsEngine>) {
        if self.engine.set(Arc::downgrade(engine)).is_err() {
            log::warn!("[crew-rooms] the event sink was already attached");
        }
    }

    pub(super) fn is_busy(&self, chat: &str) -> bool {
        self.running.lock().contains_key(chat)
    }

    /// The id of the turn `chat` runs, when it runs one that has an id.
    pub(super) fn running_turn(&self, chat: &str) -> Option<String> {
        self.running.lock().get(chat).cloned().flatten()
    }

    pub(super) fn times_freed(&self) -> u64 {
        self.freed.load(Ordering::Acquire)
    }

    /// `turn` ended in `chat`. A late end of an earlier turn leaves the
    /// running one alone.
    fn ended(&self, chat: &str, turn: Option<&str>) {
        {
            let mut running = self.running.lock();
            let other = match (running.get(chat), turn) {
                (Some(Some(running)), Some(ended)) => running != ended,
                _ => false,
            };
            if other {
                return;
            }
            running.remove(chat);
        }
        self.member_chat_freed(chat);
    }

    fn member_chat_freed(&self, chat: &str) {
        if let Some(engine) = self.engine.get().and_then(Weak::upgrade) {
            if engine.is_member_chat(chat) {
                self.freed.fetch_add(1, Ordering::AcqRel);
                engine.wake();
            }
        }
    }
}

impl EventSink for RoomsSink {
    fn emit(&self, event: &AcpEvent) {
        let Some(chat) = event.sid.as_deref() else {
            return;
        };
        match event.type_ {
            events::EVENT_PROMPT_COMPLETE => {
                let turn = event.payload.get("turnId").and_then(Value::as_str);
                self.ended(chat, turn.filter(|id| !id.is_empty()));
            }
            events::EVENT_SESSION_CLOSED => self.ended(chat, None),
            _ => {}
        }
    }

    fn note_prompt_accepted(&self, session_id: &str, turn_id: Option<&str>) {
        self.running
            .lock()
            .insert(session_id.to_string(), turn_id.map(str::to_string));
    }

    fn note_turn_claim_released(&self, session_id: &str) {
        self.member_chat_freed(session_id);
    }
}
