//! Which turn each chat runs, from the events of every agent. A member whose
//! chat gets free is what a queued turn waits for.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use parking_lot::Mutex;
use serde_json::Value;

use super::engine::RoomsEngine;
use crate::acp::events;
use crate::web::sink::{AcpEvent, EventSink};

#[derive(Default)]
struct ChatTurns {
    /// The running turn's id by chat; `None` for a turn without one.
    running: HashMap<String, Option<String>>,
    /// The running turns whose end the engine has to hear of.
    followed: HashSet<String>,
    ended: Vec<EndedTurn>,
}

/// A followed turn that ended.
pub(super) struct EndedTurn {
    pub(super) chat: String,
    pub(super) turn: String,
    pub(super) cancelled: bool,
}

/// Built before the agent manager, which takes it as a sink, and attached
/// once the engine is there.
#[derive(Default)]
pub struct RoomsSink {
    turns: Mutex<ChatTurns>,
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
        self.turns.lock().running.contains_key(chat)
    }

    /// The id of the turn `chat` runs, when it runs one that has an id.
    pub(super) fn running_turn(&self, chat: &str) -> Option<String> {
        self.turns.lock().running.get(chat).cloned().flatten()
    }

    /// Keeps the end of `turn` for [`Self::take_ended`]. `false` when `chat`
    /// does not run it any more.
    pub(super) fn follow(&self, chat: &str, turn: &str) -> bool {
        let mut turns = self.turns.lock();
        let runs = turns.running.get(chat).and_then(Option::as_deref) == Some(turn);
        if runs {
            turns.followed.insert(turn.to_string());
        }
        runs
    }

    pub(super) fn take_ended(&self) -> Vec<EndedTurn> {
        std::mem::take(&mut self.turns.lock().ended)
    }

    /// Puts back an end that could not be used yet.
    pub(super) fn keep_ended(&self, ended: EndedTurn) {
        self.turns.lock().ended.push(ended);
    }

    pub(super) fn times_freed(&self) -> u64 {
        self.freed.load(Ordering::Acquire)
    }

    /// `turn` ended in `chat`. A late end of an earlier turn leaves the
    /// running one alone.
    fn ended(&self, chat: &str, turn: Option<&str>, cancelled: bool) {
        {
            let mut turns = self.turns.lock();
            let other = match (turns.running.get(chat), turn) {
                (Some(Some(running)), Some(ended)) => running != ended,
                _ => false,
            };
            if other {
                return;
            }
            if let Some(turn) = turns.running.remove(chat).flatten() {
                if turns.followed.remove(&turn) {
                    turns.ended.push(EndedTurn {
                        chat: chat.to_string(),
                        turn,
                        cancelled,
                    });
                }
            }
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
                let cancelled =
                    event.payload.get("stopReason").and_then(Value::as_str) == Some("cancelled");
                self.ended(chat, turn.filter(|id| !id.is_empty()), cancelled);
            }
            events::EVENT_SESSION_CLOSED => self.ended(chat, None, false),
            _ => {}
        }
    }

    fn note_prompt_accepted(&self, session_id: &str, turn_id: Option<&str>) {
        self.turns
            .lock()
            .running
            .insert(session_id.to_string(), turn_id.map(str::to_string));
    }

    fn note_turn_claim_released(&self, session_id: &str) {
        self.member_chat_freed(session_id);
    }
}
