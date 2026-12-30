//! The turns that a group's routines began: how a run ended, and whether the
//! routine has said something since.
//!
//! The answer to a run is the first try of the turn that its message asked for.
//! One that a person tried again is that person's, and no run. When that try took
//! longer than the queue waits ([`STILL_WORKING`]), its member goes on, and the
//! run ends with the first entry that follows it.

use rusqlite::{params, OptionalExtension};

use super::{read_turn_row, Result, RoomStore};
use crate::crew::rooms::model::Turn;

/// Why a turn failed whose member goes on with it, and nobody waits any more.
pub const STILL_WORKING: &str = "still_working";

/// The turns with whose end a run ends, one for each run.
const ENDS_A_RUN: &str = "kind = 'turn' AND routine_json IS NOT NULL AND retry_of IS NULL
     AND CASE WHEN follows IS NULL THEN reason IS NOT 'still_working'
     ELSE EXISTS (SELECT 1 FROM entry AS tried WHERE tried.id = entry.follows
                  AND tried.reason IS 'still_working'
                  AND tried.retry_of IS NULL AND tried.follows IS NULL)
          AND NOT EXISTS (SELECT 1 FROM entry AS first WHERE first.request_id = entry.request_id
                          AND first.follows = entry.follows AND first.seq < entry.seq) END";

/// The `command_id` of the message that the run `run` posts, so it posts one.
#[must_use]
pub fn command_of_run(run: &str) -> String {
    format!("routine:{run}")
}

impl RoomStore {
    /// The turn with whose end the run `run` ends in its group. `None` as long as its
    /// member goes on after the queue stopped waiting and said nothing yet.
    pub fn turn_of_run(&self, run: &str) -> Result<Option<Turn>> {
        let turn = self
            .db
            .lock()
            .prepare_cached(&format!(
                "SELECT * FROM entry WHERE {ENDS_A_RUN} AND request_id = (
                     SELECT id FROM entry WHERE command_id = ?1 AND kind = 'message')"
            ))?
            .query_row(params![command_of_run(run)], read_turn_row)
            .optional()?;
        Ok(turn.filter(|turn| {
            turn.group_id
                .as_deref()
                .is_some_and(|id| !self.is_hidden(id))
        }))
    }

    /// The run of `group` that ended last. The clock may have been set back since, so
    /// it goes by the `rev` with which a run ended: no later change moves that.
    pub fn last_run(&self, group: &str) -> Result<Option<Turn>> {
        if self.is_hidden(group) {
            return Ok(None);
        }
        self.db
            .lock()
            .prepare_cached(&format!(
                "SELECT * FROM entry WHERE {ENDS_A_RUN} AND group_id = ?1
                 AND finished_at IS NOT NULL
                 ORDER BY COALESCE(posted_rev, rev) DESC LIMIT 1"
            ))?
            .query_row(params![group], read_turn_row)
            .optional()
    }

    /// The turns of runs that took too long, and whose members did not end since.
    pub fn outlived_runs(&self) -> Result<Vec<Turn>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT * FROM entry WHERE kind = 'turn' AND routine_json IS NOT NULL
             AND retry_of IS NULL AND follows IS NULL AND reason IS 'still_working'
             AND NOT EXISTS (SELECT 1 FROM entry AS next WHERE next.request_id = entry.request_id
                             AND next.follows = entry.id)
             ORDER BY seq",
        )?;
        let turns = query.query_map([], read_turn_row)?.collect();
        turns
    }

    /// Whether the routine of `turn` has said something in a later run.
    pub fn ran_since(&self, turn: &Turn) -> Result<bool> {
        let Some(routine) = &turn.routine else {
            return Ok(false);
        };
        self.db
            .lock()
            .prepare_cached(&format!(
                "SELECT EXISTS (SELECT 1 FROM entry WHERE {ENDS_A_RUN} AND group_id = ?1 AND seq > ?2
                     AND state = 'done' AND text IS NOT NULL
                     AND CASE WHEN json_valid(routine_json)
                         THEN json_extract(routine_json, '$.id') END = ?3)"
            ))?
            .query_row(params![turn.group_id, turn.seq, routine.id], |row| {
                row.get(0)
            })
    }
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
