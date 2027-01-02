//! In what order a group's talk stands. The answers stand as they were sent, and everybody who is still
//! at it stands under them (`model::crew_reading`). This is what the room cannot know of a turn.

use std::collections::BTreeMap;

use model::crew_rooms::{Item, Known, Reading, Turn};

use super::super::group_turn::{at_work, follows};
use super::super::rooms::GroupRoom;
use super::super::{works_group, works_rounds};
use crate::State;

/// When the turns of a group asked the person for something that has no time of its own: a question, or
/// what only their chat can show. By the turn, with what it asked.
pub(in crate::crew) type Asked = BTreeMap<String, (String, i64)>;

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
        asked: asked_at(s, room, turn),
        pauses: room.room.writing(turn).is_some() && follows(s, room) && room.has_quiet_row(turn),
        ends: !turn.open() && chat.is_some_and(|(chat, own)| s.made_awaited(chat, own)),
    }
}

/// When `turn` asked the person, by the card that is in the talk.
fn asked_at(s: &State, room: &GroupRoom, turn: &Turn) -> Option<i64> {
    if !turn.open() {
        return None;
    }
    let at = |waits: bool| s.turn_requests(turn).filter(move |r| r.is_pending() == waits).map(|r| r.created_at as i64);
    at(true).min().or_else(|| at(false).max()).or_else(|| room.asked.get(&turn.id).map(|(_, at)| *at))
}

/// The key of the row that shows `turn`.
pub(in crate::crew) fn row_of(reading: &Reading<'_>, turn: &str) -> Option<String> {
    let shows = |item: &&Item| match item {
        Item::Turn(one) | Item::Chain { cap: one, .. } => one.id == turn,
        Item::AtWork(turns) => turns.iter().any(|one| one.id == turn),
        Item::Message(_) | Item::Stopped(_) => false,
    };
    reading.items.iter().find(shows).map(super::key)
}

impl State {
    /// Note when a turn of the group `id` asked: under all that was sent until then.
    pub(in crate::crew) fn note_asks(&mut self, id: &str) -> bool {
        let Some(group) = self.crew_ui.rooms.group(id) else { return false };
        let asks = group.room.turns().filter(|turn| turn.open() && self.turn_needs(turn));
        let what = |turn: &Turn| self.turn_question(turn).map_or_else(String::new, |asks| asks.question_id.clone());
        let now = group.room.last_sent_at();
        let is_new = |turn: &Turn, what: &String| group.asked.get(&turn.id).is_none_or(|(before, _)| before != what);
        let new: Vec<_> = asks.map(|turn| (turn, what(turn))).filter(|(turn, what)| is_new(turn, what)).collect();
        let new: Vec<_> = new.into_iter().map(|(turn, what)| (turn.id.clone(), (what, now))).collect();
        let changed = !new.is_empty();
        let group = self.crew_ui.rooms.group_mut(id);
        group.asked.extend(new);
        let room = &group.room;
        group.asked.retain(|turn, _| room.turn(turn).is_some_and(Turn::open));
        changed
    }
}
