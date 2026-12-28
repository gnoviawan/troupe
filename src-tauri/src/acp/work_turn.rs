//! For whom a sub-agent works. What it does counts as done in the chat turn
//! that started it, however long it takes and whatever its chat does by then.

use std::sync::Arc;

use parking_lot::Mutex;

use crate::crew::rooms::{asks_first, installed_work_for, member_turn_of, WorkFor};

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

    /// It works for `turn` from here on.
    pub fn becomes(&self, turn: String) {
        *self.0.lock() = Some(turn);
    }

    /// What a sub-agent works for that was done with this and got `more` to do.
    /// It cannot refuse that here, but when this has it ask, it does not stop
    /// asking. Changes nothing: another sub-agent that still runs may share
    /// this.
    pub(crate) fn then(&self, more: &Self) -> Self {
        let takes = match More::of(self.get().as_deref(), more.get().as_deref()) {
            More::Same => false,
            More::Replaces => true,
            More::Apart => more.asking().is_some() || self.asking().is_none(),
        };
        let work = if takes { more } else { self };
        work.clone()
    }
}

/// What more to do makes of the work a sub-agent has. That counts for one turn
/// at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum More {
    /// It goes on for the turn it works for.
    Same,
    /// It works for the turn that gave it more.
    Replaces,
    /// Each is for someone else, so it cannot count for both.
    Apart,
}

impl More {
    /// For a sub-agent that works for the turn `doing` and gets more to do from
    /// the turn `more`. Work for a group, whether that asks or not, or work a
    /// member began by itself replaces work that is neither, and never the
    /// other way round. It reads the store of the groups.
    pub(crate) fn of(doing: Option<&str>, more: Option<&str>) -> Self {
        let whom = |turn: Option<&str>| turn.map_or(WorkFor::NoGroup, installed_work_for);
        match (whom(doing), whom(more)) {
            (_, WorkFor::NoGroup) => Self::Same,
            (WorkFor::NoGroup, _) => Self::Replaces,
            (doing, more) if doing == more => Self::Replaces,
            _ => Self::Apart,
        }
    }
}

impl PartialEq for WorkTurn {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl Eq for WorkTurn {}
