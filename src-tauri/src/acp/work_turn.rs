//! For whom a sub-agent works. What it does counts as done in the chat turn
//! that started it, however long it takes and whatever its chat does by then.

use std::sync::Arc;

use parking_lot::Mutex;

use crate::crew::rooms::{asks_first, member_turn_of};

/// The chat turn a sub-agent works for. Its run and the route of its session
/// share it. Empty in a chat that is no crew member's.
#[derive(Debug, Clone, Default)]
pub struct WorkTurn(Arc<Mutex<Option<String>>>);

impl WorkTurn {
    #[must_use]
    pub fn new(turn: Option<String>) -> Self {
        Self(Arc::new(Mutex::new(turn)))
    }

    /// What `chat` works for now.
    #[must_use]
    pub fn of_chat(chat: &str) -> Self {
        Self::new(member_turn_of(chat))
    }

    #[must_use]
    pub fn get(&self) -> Option<String> {
        self.0.lock().clone()
    }

    /// The turn, when the sub-agent asks first in its work.
    #[must_use]
    pub fn asking(&self) -> Option<String> {
        self.get().filter(|turn| asks_first(turn))
    }

    /// The sub-agent got more to do before it was done, from work that has it
    /// ask first: it does so from here on.
    pub fn ask_as(&self, turn: String) {
        *self.0.lock() = Some(turn);
    }
}

impl PartialEq for WorkTurn {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl Eq for WorkTurn {}
