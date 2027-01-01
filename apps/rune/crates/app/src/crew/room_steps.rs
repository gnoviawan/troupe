//! What the turns of a group did in their members' chats, as far as it was read: the steps that
//! Detailed and an open hand-off show, and whether somebody who decides about a message already works.

use model::crew_rooms::{self, Step, Turn};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::{GroupRoom, RoomCall, unknown};
use crate::State;
use crate::crew::members::Call;
use crate::ids::now_ms;
use crate::sync::Pending;

/// How many reads of tool steps run at once.
const STEP_READS: usize = 4;
/// How often a turn's steps are asked for before the page shows none.
const STEP_TRIES: u8 = 3;
/// How long after a failed read of steps the next one is, times the tries so far.
const STEP_RETRY_MS: f64 = 5_000.0;
/// How often is looked whether somebody who decides has begun to work. The host tells of their first
/// words, and not of their first step.
const LOOK_MS: f64 = 3_000.0;

/// What a turn did in the member's chat, as far as it was read.
#[derive(Default)]
pub(crate) struct Steps {
    rows: Vec<Step>,
    reading: bool,
    /// The turn's `rev` when they were last read.
    read: Option<i64>,
    /// When they were last asked for.
    asked_at: f64,
    /// Reads that failed since the last good one, and when the next may go.
    failed: u8,
    again_at: f64,
}

impl Steps {
    fn can_read(&self, now: f64) -> bool {
        !self.reading && self.failed < STEP_TRIES && now >= self.again_at
    }

    /// Nothing was read yet, or the turn has changed since.
    fn due(&self, rev: i64, now: f64) -> bool {
        self.read != Some(rev) && self.can_read(now)
    }

    /// What was read stays until a newer read is here.
    pub(super) fn read_again(&mut self) {
        self.read = None;
        self.failed = 0;
        self.again_at = 0.0;
    }

    /// A read on the old link never answers.
    pub(super) fn relink(&mut self) {
        self.reading = false;
        self.failed = 0;
        self.again_at = 0.0;
    }
}

impl GroupRoom {
    pub fn steps(&self, turn: &str) -> &[Step] {
        self.steps.get(turn).map_or(&[], |steps| steps.rows.as_slice())
    }

    /// Whether `turn` is of somebody who decides and did nothing yet, as far as is known. They run, so
    /// that can change.
    fn is_looked_at(&self, turn: &Turn) -> bool {
        turn.started_at.is_some() && self.room.decides(turn) && self.steps(&turn.id).is_empty()
    }
}

impl State {
    /// The steps of `every` turn, as a group shows them in Detailed, or only those of an open
    /// hand-off. Each is read when it shows, and again when its turn changed. Those of who decides
    /// about a message are read until there are some.
    pub(super) fn read_shown_steps(&mut self, id: &str, every: bool) {
        let rooms = &mut self.crew_ui.rooms;
        if rooms.no_steps || rooms.unsupported {
            return;
        }
        let Some(group) = rooms.groups.get_mut(id) else { return };
        let free = STEP_READS.saturating_sub(group.steps.values().filter(|steps| steps.reading).count());
        let now = now_ms();
        let due = |turn: &&Turn| {
            let steps = group.steps.get(&turn.id);
            let shows = turn.started_at.is_some() && (every || group.open_rows.contains(&turn.id));
            let looks = || steps.is_none_or(|steps| steps.can_read(now) && now - steps.asked_at >= LOOK_MS);
            shows && steps.is_none_or(|steps| steps.due(turn.rev, now)) || group.is_looked_at(turn) && looks()
        };
        let reads: Vec<(String, i64)> =
            group.room.turns().filter(due).take(free).map(|turn| (turn.id.clone(), turn.rev)).collect();
        for (turn, _) in &reads {
            let steps = group.steps.entry(turn.clone()).or_default();
            (steps.reading, steps.asked_at) = (true, now);
        }
        for (turn, rev) in reads {
            let payload = json!({"turnId": turn});
            let call = RoomCall::Steps { group: id.to_owned(), turn, rev };
            self.raw_call_with("crew_turn_steps", payload, |_| Pending::Crew(Call::Room(call, 0)));
        }
    }

    /// In how many seconds somebody who decides in a group on screen is looked at again.
    pub(in crate::crew) fn next_look_at_steps(&self) -> Option<f64> {
        let rooms = &self.crew_ui.rooms;
        if rooms.no_steps || rooms.unsupported || self.session.status != client::link::Status::Live {
            return None;
        }
        let shown = self.groups_on_screen();
        let mut groups = shown.iter().filter_map(|id| rooms.group(id));
        groups.any(|group| group.room.turns().any(|turn| group.is_looked_at(turn))).then_some(LOOK_MS / 1000.0)
    }

    pub(super) fn steps_read(&mut self, id: &str, turn: &str, rev: i64, result: Result<Option<Value>, WsError>, closed: bool) {
        let rooms = &mut self.crew_ui.rooms;
        // A host without the command shows no steps, and no error.
        rooms.no_steps |= matches!(&result, Err(e) if unknown(e) || e.code == "forbidden");
        let Some(group) = rooms.groups.get_mut(id) else { return };
        let steps = group.steps.entry(turn.to_owned()).or_default();
        steps.reading = false;
        match result {
            Ok(value) => {
                steps.read = Some(rev);
                steps.failed = 0;
                steps.rows = value.as_ref().map(crew_rooms::parse_steps).unwrap_or_default();
            }
            Err(_) if closed => {}
            Err(_) => {
                steps.failed += 1;
                steps.again_at = now_ms() + STEP_RETRY_MS * f64::from(steps.failed);
            }
        }
    }
}
