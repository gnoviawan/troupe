//! In what order a group's talk stands. The answers stand as they were sent, and everybody who is still
//! at it stands under them (`model::crew_reading`). This is what the room cannot know of a turn.

use std::collections::{BTreeMap, BTreeSet};

use model::crew_rooms::{Item, Known, Reading, Turn};

use super::super::group_turn::{at_work, follows};
use super::super::rooms::GroupRoom;
use super::super::{works_group, works_rounds};
use crate::State;

/// What a turn waits for the person with, and where its row stands for that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::crew) struct Ask {
    at: i64,
    /// Its requests and its question. What only its chat can show has no name.
    names: BTreeSet<String>,
    /// The person did not answer all of it yet.
    waits: bool,
}

/// By the turn.
pub(in crate::crew) type Asked = BTreeMap<String, Ask>;

pub(in crate::crew) fn reading<'a>(s: &State, room: &'a GroupRoom) -> Reading<'a> {
    let mut out = room.room.read(s.crew.detailed, &room.open_chains, |turn| known(s, room, turn));
    if !s.crew.detailed {
        works_rounds::leave_out(s, &room.room, &mut out);
    }
    works_group::leave_out(s, room, &mut out);
    out
}

pub(in crate::crew) fn known(s: &State, room: &GroupRoom, turn: &Turn) -> Known {
    let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
    // What somebody began and then tried again has its steps with the newer turn.
    let begun = || !turn.open() && at_work::has_begun(s, room, turn) && !room.room.retried(&turn.id);
    Known {
        shows: s.turn_shows(turn) || begun(),
        needs: s.turn_needs(turn),
        asked: ask(s, room, turn).map(|ask| ask.at),
        pauses: room.room.writing(turn).is_some() && follows(s, room) && room.has_quiet_row(turn),
        ends: !turn.open() && chat.is_some_and(|(chat, own)| s.made_awaited(chat, own)),
    }
}

/// What `turn` asks the person, or asked last. Its row keeps its place as long as something of it
/// waits: a card that stood behind the one they answer takes the place of that one, under their hand.
/// Once all of it is answered, the next thing it asks is new, and stands under all that was sent until
/// then.
fn ask(s: &State, room: &GroupRoom, turn: &Turn) -> Option<Ask> {
    if !turn.open() {
        return None;
    }
    let at = |waits: bool| s.turn_requests(turn).filter(move |r| r.is_pending() == waits).map(|r| r.created_at as i64);
    let noted = room.asked.get(&turn.id);
    if !s.turn_needs(turn) {
        let answered = || at(false).max().map(|at| Ask { at, names: BTreeSet::new(), waits: false });
        return noted.map(|ask| Ask { waits: false, ..ask.clone() }).or_else(answered);
    }
    let requests = s.turn_requests(turn).filter(|r| r.is_pending()).map(|r| &r.request_id);
    let names: BTreeSet<String> = requests.chain(s.turn_question(turn).map(|asks| &asks.question_id)).cloned().collect();
    // The chat can say that it waits before the request or the question is here, and a moment longer.
    let same = |ask: &&Ask| ask.waits && (names.is_empty() || ask.names.is_empty() || !names.is_disjoint(&ask.names));
    match noted.filter(same) {
        Some(ask) if names.is_empty() => Some(ask.clone()),
        Some(ask) => Some(Ask { names, ..ask.clone() }),
        None => Some(Ask { at: at(true).min().unwrap_or_else(|| room.room.last_sent_at()), names, waits: true }),
    }
}

/// The key of the row that shows `turn`. Who has none of their own is in the line of who is at work.
pub(in crate::crew) fn row_of(reading: &Reading<'_>, turn: &str) -> Option<String> {
    let shows = |item: &&Item| match item {
        Item::Turn(one) | Item::Chain { cap: one, .. } => one.id == turn,
        Item::AtWork(turns) => turns.iter().any(|one| one.id == turn),
        Item::Message(_) | Item::Stopped(_) => false,
    };
    reading.items.iter().find(shows).map(super::key)
}

/// Whether `turn` has a row of its own.
pub(in crate::crew) fn has_row(reading: &Reading<'_>, turn: &str) -> bool {
    reading.items.iter().any(|item| matches!(item, Item::Turn(one) | Item::Chain { cap: one, .. } if one.id == turn))
}

impl State {
    /// Note what the turns of the group `id` ask, so that the next thing can be told from it.
    pub(in crate::crew) fn note_asks(&mut self, id: &str) -> bool {
        let Some(group) = self.crew_ui.rooms.group(id) else { return false };
        let asks = group.room.turns().filter_map(|turn| Some((turn.id.clone(), ask(self, group, turn)?)));
        let asks: Asked = asks.collect();
        let before = std::mem::replace(&mut self.crew_ui.rooms.group_mut(id).asked, asks);
        before != self.crew_ui.rooms.group_mut(id).asked
    }
}

#[cfg(test)]
#[path = "group_order_tests.rs"]
mod tests;
