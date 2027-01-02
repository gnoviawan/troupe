//! How the words of a group's turns come in: they stand still while a card waits for an answer, so
//! that the card does too, and a turn whose words stop coming says what its teammate does instead.
//! Where the card is out of view, the turns whose words it holds say where it waits. After the
//! answer the talk stays where it was: what was held is read from there on. So it does when somebody
//! else sends an answer while a card waits: that stands under the card, which does not go up for it.

use std::collections::{BTreeMap, BTreeSet};

use model::crew_requests::ApprovalRequest;
use model::crew_rooms::{self, Room, Turn};
use serde_json::Value;

use super::card_places::Side;
use super::group_turn::at_work;
use super::rooms::{GroupRoom, RoomsUi};
use crate::State;

/// How long without a new word until nobody can say any more that a teammate writes.
pub(crate) const QUIET_SECS: f64 = 10.0;
/// How long after held words came out it shows whether they fit in view, in seconds.
const CAME_OUT: f64 = 0.1;

#[derive(Default)]
struct Pulse {
    /// When the last words came. None until the next tick.
    at: Option<f64>,
    quiet: bool,
    /// A row under the words says what the teammate does. It neither comes nor goes while the words
    /// stand still.
    row: bool,
}

/// How the words of one group come in.
#[derive(Default)]
pub(crate) struct Pulses {
    turns: BTreeMap<String, Pulse>,
    /// Held words came out under who was at the end of the talk, which it does not follow since.
    came_out: Option<f64>,
    /// How many had left the block of those at work, while a card waits in view.
    left: Option<usize>,
}

impl Pulses {
    /// A frame of the group came, with or without words. `still` while they stand still.
    pub(super) fn heard(&mut self, frame: &Value, still: bool) {
        for turn in pieces(frame) {
            let pulse = self.turns.entry(turn.to_owned()).or_default();
            *pulse = Pulse { at: None, quiet: false, row: pulse.row && still };
        }
    }

    /// The whole state of the group came. It does not say when the words in it were written, so a
    /// turn nobody followed until now counts as quiet until more comes.
    pub(super) fn heard_all(&mut self, frame: &Value, still: bool) {
        for turn in pieces(frame).filter(|turn| !self.turns.contains_key(*turn)).collect::<Vec<_>>() {
            let quiet = Pulse { at: Some(f64::NEG_INFINITY), quiet: true, row: !still };
            self.turns.insert(turn.to_owned(), quiet);
        }
    }

    /// Nobody follows the group any more.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// Whether something else shows than before, and when to look again.
    fn tick(&mut self, room: &Room, now: f64) -> (bool, Option<f64>) {
        let has_words = |turn: &Turn| room.words_came(turn) || room.writing(turn).is_some();
        self.turns.retain(|turn, _| room.turn(turn).is_none_or(has_words));
        let (mut changed, mut next) = (false, None::<f64>);
        for pulse in self.turns.values_mut() {
            let due = *pulse.at.get_or_insert(now) + QUIET_SECS;
            let quiet = now >= due;
            if !quiet {
                next = Some(next.map_or(due, |next| next.min(due)));
            }
            let row = if room.keeps_words() { pulse.row } else { quiet };
            changed |= (pulse.quiet, pulse.row) != (quiet, row);
            (pulse.quiet, pulse.row) = (quiet, row);
        }
        (changed, next)
    }
}

/// The turns whose words a frame has.
fn pieces(frame: &Value) -> impl Iterator<Item = &str> {
    let pieces = frame.get("live").and_then(Value::as_array);
    pieces.into_iter().flatten().filter_map(|piece| piece.get("turnId")?.as_str())
}

impl RoomsUi {
    /// The groups whose words stand still.
    pub(super) fn held(&self) -> String {
        let held = self.groups.iter().filter(|(_, group)| group.room.keeps_words());
        held.map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(" ")
    }
}

impl GroupRoom {
    /// Words of this turn come in, also when they do not show yet.
    pub(super) fn is_writing(&self, turn: &Turn) -> bool {
        self.room.words_came(turn) && self.pulses.turns.get(&turn.id).is_some_and(|pulse| !pulse.quiet)
    }

    /// The words of this turn stopped coming, and a row under them says what goes on.
    pub(super) fn has_quiet_row(&self, turn: &Turn) -> bool {
        self.pulses.turns.get(&turn.id).is_some_and(|pulse| pulse.row)
    }

    /// For a scene: nobody has written for a while.
    pub(super) fn fall_quiet(&mut self) {
        self.pulses.tick(&self.room, -QUIET_SECS);
        self.pulses.tick(&self.room, 0.0);
    }
}

impl State {
    /// The cards in this group's talk that can be answered now.
    fn group_cards(&self, id: &str) -> Vec<&str> {
        let Some(shown) = self.crew_ui.rooms.group(id) else { return Vec::new() };
        let group = self.group_named(id);
        let takes = |r: &&ApprovalRequest| {
            r.is_pending() && r.offer(false).answerable() && !self.crew_answer_out(&r.request_id) && self.crew_turn_shows(r)
        };
        let of_turns = shown.room.turns().flat_map(|turn| self.turn_requests(turn));
        let requests = of_turns.chain(group.into_iter().flat_map(|group| self.stray_requests(group)));
        let requests = requests.filter(|_| !self.crew_ui.approvals.view_only).filter(takes);
        let locked = self.groups_locked().is_some() || group.is_some_and(|group| group.archived);
        let questions = shown.room.turns().filter(|_| !locked).filter_map(|turn| self.turn_question(turn));
        requests.map(|r| r.request_id.as_str()).chain(questions.map(|asks| asks.question_id.as_str())).collect()
    }

    /// Whether one of them is near what shows. One whose place is not known counts as near.
    fn group_card_waits(&self, id: &str) -> bool {
        let talk = crew_rooms::scope(id);
        let places = &self.crew_ui.approval.stood.places;
        self.group_cards(id).into_iter().any(|card| !places.is_far(&talk, card))
    }

    /// Where the card is that holds this group's words. None when one is in view.
    pub(super) fn group_card_out_of_view(&self, id: &str) -> Option<Side> {
        let talk = crew_rooms::scope(id);
        let places = &self.crew_ui.approval.stood.places;
        let mut sides = self.group_cards(id).into_iter().map(|card| places.side(&talk, card));
        let first = sides.next()??;
        sides.all(|side| side.is_some()).then_some(first)
    }

    /// Whether a teammate's chat on screen has a card that waits for an answer.
    pub(super) fn chat_card_waits(&self, chat: &str) -> bool {
        self.crew_chat_request(chat).is_some() || self.crew_question(chat).is_some()
    }

    /// Let the words of each group stand still or go on, and note which stopped coming.
    pub(super) fn crew_words_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let shown: BTreeSet<String> = self.groups_on_screen().into_iter().collect();
        let waits: BTreeSet<String> = shown.iter().filter(|id| self.group_card_waits(id)).cloned().collect();
        let own = self.crew_viewed_chat().filter(|chat| self.chat_card_waits(chat));
        let talks = waits.iter().cloned().chain(own).collect();
        let before = std::mem::replace(&mut self.crew_ui.approval.stood.talks, talks);
        // What still grows above the new card lands, or it would slide with its buttons.
        let mut changed = !self.crew_ui.approval.stood.talks.is_subset(&before);
        if changed {
            tx.settle_keep_scroll();
        }
        let left = |id: &String| Some((id.clone(), at_work::left(self, self.crew_ui.rooms.group(id)?)));
        let left: BTreeMap<String, usize> = waits.iter().filter_map(left).collect();
        let rooms = &mut self.crew_ui.rooms;
        for (id, group) in &mut rooms.groups {
            let left = left.get(id).copied();
            let before = std::mem::replace(&mut group.pulses.left, left);
            let sent = before.is_some() && left.is_some() && before != left;
            let held = group.room.keep_words(waits.contains(id));
            changed |= held;
            let came_out = held || sent;
            let talk = crew_rooms::scope(id);
            let at_end = shown.contains(id) && !self.session.chat.reader.is_away(&talk);
            let key = ui::chat::scroll_key(&talk);
            if came_out && at_end {
                tx.release_stick_bottom(key);
                rooms.reads.look_again(id);
                group.pulses.came_out = Some(now);
                tx.wake_at(now + CAME_OUT);
            } else if group.pulses.came_out.is_some_and(|at| now >= at + CAME_OUT) {
                group.pulses.came_out = None;
                // All of them are in view, so the talk follows its end again.
                if at_end {
                    tx.scroll_to_bottom_instant(key);
                }
            }
            let (other, next) = group.pulses.tick(&group.room, now);
            changed |= other;
            if let Some(next) = next {
                tx.wake_at(next);
            }
        }
        changed
    }
}
