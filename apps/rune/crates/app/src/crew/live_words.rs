//! How the words of a group's turns come in: they stand still while a card waits for an answer, so
//! that the card does too, and a turn whose words stop coming says what its teammate does instead.

use std::collections::{BTreeMap, BTreeSet};

use model::crew_requests::ApprovalRequest;
use model::crew_rooms::{Room, Turn};
use serde_json::Value;

use super::rooms::GroupRoom;
use crate::State;

/// How long without a new word until nobody can say any more that a teammate writes.
pub(crate) const QUIET_SECS: f64 = 10.0;

#[derive(Default)]
struct Pulse {
    /// When the last words came. None until the next tick.
    at: Option<f64>,
    quiet: bool,
    /// A row under the words says what the teammate does. It neither comes nor goes while the words
    /// stand still.
    row: bool,
}

/// How the words of one group come in, by turn.
#[derive(Default)]
pub(crate) struct Pulses(BTreeMap<String, Pulse>);

impl Pulses {
    /// A frame of the group came, with or without words. `still` while they stand still.
    pub(super) fn heard(&mut self, frame: &Value, still: bool) {
        let pieces = frame.get("live").and_then(Value::as_array);
        for turn in pieces.into_iter().flatten().filter_map(|piece| piece.get("turnId")?.as_str()) {
            let pulse = self.0.entry(turn.to_owned()).or_default();
            *pulse = Pulse { at: None, quiet: false, row: pulse.row && still };
        }
    }

    /// Whether something else shows than before, and when to look again.
    fn tick(&mut self, room: &Room, now: f64) -> (bool, Option<f64>) {
        let has_words = |turn: &Turn| room.words_came(turn) || room.writing(turn).is_some();
        self.0.retain(|turn, _| room.turn(turn).is_none_or(has_words));
        let (mut changed, mut next) = (false, None::<f64>);
        for pulse in self.0.values_mut() {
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

impl GroupRoom {
    /// Words of this turn come in, also when they do not show yet.
    pub(super) fn is_writing(&self, turn: &Turn) -> bool {
        self.room.words_came(turn) && !self.pulses.0.get(&turn.id).is_some_and(|pulse| pulse.quiet)
    }

    /// The words of this turn stopped coming, and a row under them says what goes on.
    pub(super) fn has_quiet_row(&self, turn: &Turn) -> bool {
        self.pulses.0.get(&turn.id).is_some_and(|pulse| pulse.row)
    }

    /// For a scene: nobody has written for a while.
    pub(super) fn fall_quiet(&mut self) {
        self.pulses.tick(&self.room, -QUIET_SECS);
        self.pulses.tick(&self.room, 0.0);
    }
}

impl State {
    /// Whether a card in this group's talk can be answered now and is near what shows. One whose
    /// place is not known counts as near.
    fn group_card_waits(&self, id: &str) -> bool {
        let Some(shown) = self.crew_ui.rooms.group(id) else { return false };
        let group = self.group_named(id);
        let near = |id: &str| !self.crew_ui.approval.stood.places.is_far(id);
        let takes = |r: &ApprovalRequest| {
            r.is_pending() && r.offer(false).answerable() && !self.crew_answer_out(&r.request_id) && self.crew_turn_shows(r)
        };
        let of_turns = shown.room.turns().flat_map(|turn| self.turn_requests(turn));
        let mut requests = of_turns.chain(group.into_iter().flat_map(|group| self.stray_requests(group)));
        if !self.crew_ui.approvals.view_only && requests.any(|r| takes(r) && near(&r.request_id)) {
            return true;
        }
        let locked = self.groups_locked().is_some() || group.is_some_and(|group| group.archived);
        let mut questions = shown.room.turns().filter_map(|turn| self.turn_question(turn));
        !locked && questions.any(|asks| near(&asks.question_id))
    }

    /// Let the words of each group stand still or go on, and note which stopped coming.
    pub(super) fn crew_words_tick(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let shown = self.groups_on_screen().into_iter();
        let waits: BTreeSet<String> = shown.filter(|id| self.group_card_waits(id)).collect();
        let mut changed = false;
        for (id, group) in &mut self.crew_ui.rooms.groups {
            changed |= group.room.keep_words(waits.contains(id));
            let (other, next) = group.pulses.tick(&group.room, now);
            changed |= other;
            if let Some(next) = next {
                tx.wake_at(next);
            }
        }
        changed
    }
}
