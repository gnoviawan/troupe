//! For whom a sub-agent works. What it does counts as done in the chat turn
//! that started it, however long it takes and whatever its chat does by then.

use std::sync::Arc;

use parking_lot::Mutex;

use crate::crew::rooms::{
    began_alone, installed_work_for, member_turn_of, must_ask, reported_in, unseen_in, Unseen,
    WorkFor,
};

/// The chat turn a sub-agent works for. Its run and the route of its session
/// share it. Empty in a chat that is no crew member's.
#[derive(Debug, Clone, Default)]
pub struct WorkTurn(Arc<Mutex<Option<String>>>);

impl WorkTurn {
    #[must_use]
    pub fn new(turn: Option<String>) -> Self {
        Self(Arc::new(Mutex::new(turn)))
    }

    /// What `chat` works for now. When one of its sub-agents reported other
    /// work that is judged more strictly, `chat` may go on with that.
    #[must_use]
    pub fn of_chat(chat: &str) -> Self {
        Works::of_chat(chat).first
    }

    #[must_use]
    pub fn get(&self) -> Option<String> {
        self.0.lock().clone()
    }

    /// The turn, when the sub-agent asks first in its work.
    #[must_use]
    pub fn asking(&self) -> Option<String> {
        self.get().filter(|turn| must_ask(turn))
    }

    /// For whom it is, and the unseen words that have it ask.
    fn whom(&self) -> (WorkFor, Option<Unseen>) {
        whom(self.get().as_deref())
    }

    /// It works for `turn` from here on.
    pub fn becomes(&self, turn: String) {
        *self.0.lock() = Some(turn);
    }

    /// What a sub-agent works for that was done with this and got `more` to do.
    /// It cannot refuse that here, but when this has it ask, it does not stop
    /// asking. Changes nothing: another sub-agent that still runs may share
    /// this.
    fn then(&self, more: &Self) -> Self {
        let takes = match More::of(self.get().as_deref(), more.get().as_deref()) {
            More::Same => false,
            More::Replaces => true,
            More::Apart => more.asking().is_some() || self.asking().is_none(),
        };
        let work = if takes { more } else { self };
        work.clone()
    }

    /// The one of the two that is judged more strictly: work begun alone, or
    /// that the host cannot place, then work of a group that asks, then any
    /// other. This one when both are judged alike.
    fn stricter<'a>(&'a self, other: &'a Self) -> &'a Self {
        let judged = |work: &Self| {
            let turn = work.get();
            let turn = turn.as_deref();
            (turn.is_some_and(began_alone), turn.is_some_and(must_ask))
        };
        if judged(other) > judged(self) {
            other
        } else {
            self
        }
    }

    /// What a sub-agent got more to do for, when either this or `chat` gave it
    /// and the host cannot tell which.
    fn or_of<'a>(&'a self, chat: &'a Self) -> &'a Self {
        match More::of(self.get().as_deref(), chat.get().as_deref()) {
            More::Same => self,
            More::Replaces => chat,
            More::Apart => self.stricter(chat),
        }
    }
}

/// All that a sub-agent inside a chat's own agent, or the chat, may be doing.
/// How strictly each is judged can change meanwhile, so none is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Works {
    /// What it does as far as the host can tell. Its requests are shown there.
    first: WorkTurn,
    /// For whom else it may work, each once. The member's own work only when it
    /// asks because of unseen words.
    also: Vec<WorkTurn>,
}

impl From<WorkTurn> for Works {
    fn from(first: WorkTurn) -> Self {
        Self {
            first,
            also: Vec::new(),
        }
    }
}

impl Works {
    /// The newest work of `chat`, and what its sub-agents reported to it.
    pub(crate) fn of_chat(chat: &str) -> Self {
        let mut works = Self::from(WorkTurn::new(member_turn_of(chat)));
        for turn in reported_in(chat) {
            works.add(&WorkTurn::new(Some(turn)));
        }
        works
    }

    pub(crate) fn first(&self) -> &WorkTurn {
        &self.first
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &WorkTurn> {
        std::iter::once(&self.first).chain(&self.also)
    }

    /// It may do `work` too from here on. The stricter one comes first.
    pub(crate) fn add(&mut self, work: &WorkTurn) {
        let first = self.first.stricter(work).clone();
        let before = std::mem::replace(&mut self.first, first);
        self.keep(&before);
        self.keep(work);
    }

    pub(crate) fn add_all(&mut self, more: &Self) {
        for work in more.all() {
            self.add(work);
        }
    }

    fn keep(&mut self, work: &WorkTurn) {
        let whom = work.whom();
        if whom != (WorkFor::NoGroup, None) && self.all().all(|work| work.whom() != whom) {
            self.also.push(work.clone());
        }
    }

    /// [`WorkTurn::then`] for one that was done with these and got `more`.
    pub(crate) fn then(&self, more: &Self) -> Self {
        let mut works = Self::from(self.first.then(&more.first));
        for work in self.also.iter().chain(more.all()) {
            works.keep(work);
        }
        works
    }

    /// [`WorkTurn::or_of`] for one that got more from this or from `chat`.
    pub(crate) fn or_of(&self, chat: &Self) -> Self {
        let mut works = Self::from(self.first.or_of(&chat.first).clone());
        works.add_all(self);
        works.add_all(chat);
        works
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
    /// other way round. So does work that asks because of unseen words. It reads the store of the groups.
    pub(crate) fn of(doing: Option<&str>, more: Option<&str>) -> Self {
        match (whom(doing), whom(more)) {
            (_, (WorkFor::NoGroup, None)) => Self::Same,
            ((WorkFor::NoGroup, None), _) => Self::Replaces,
            // The same people, and only what it does asks: it goes on asking.
            ((doing, Some(_)), (more, None)) if doing == more => Self::Same,
            ((doing, _), (more, _)) if doing == more => Self::Replaces,
            _ => Self::Apart,
        }
    }
}

fn whom(turn: Option<&str>) -> (WorkFor, Option<Unseen>) {
    turn.map_or((WorkFor::NoGroup, None), |turn| {
        (installed_work_for(turn), unseen_in(turn))
    })
}

impl PartialEq for WorkTurn {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl Eq for WorkTurn {}
