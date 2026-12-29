//! The turns that a group's routines began: how a run ended, and whether the
//! routine has said something since.
//!
//! The answer to a run is the first try of the turn that its message asked for.
//! One that a person tried again is that person's, and no run.

use rusqlite::{params, OptionalExtension};

use super::{read_turn_row, Result, RoomStore};
use crate::crew::rooms::model::Turn;

/// The turns of runs. The same as `engine::routine::is_of_a_run`.
const OF_A_RUN: &str = "kind = 'turn' AND routine_json IS NOT NULL
     AND retry_of IS NULL AND follows IS NULL";

/// The `command_id` of the message that the run `run` posts, so it posts one.
#[must_use]
pub fn command_of_run(run: &str) -> String {
    format!("routine:{run}")
}

impl RoomStore {
    /// The turn that answers the run `run` in its group.
    pub fn turn_of_run(&self, run: &str) -> Result<Option<Turn>> {
        let turn = self
            .db
            .lock()
            .prepare_cached(&format!(
                "SELECT * FROM entry WHERE {OF_A_RUN} AND request_id = (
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

    /// The run of `group` that ended last.
    pub fn last_run(&self, group: &str) -> Result<Option<Turn>> {
        if self.is_hidden(group) {
            return Ok(None);
        }
        self.db
            .lock()
            .prepare_cached(&format!(
                "SELECT * FROM entry WHERE {OF_A_RUN} AND group_id = ?1 AND finished_at IS NOT NULL
                 ORDER BY finished_at DESC, rev DESC LIMIT 1"
            ))?
            .query_row(params![group], read_turn_row)
            .optional()
    }

    /// Whether the routine of `turn` has said something in a later run.
    pub fn ran_since(&self, turn: &Turn) -> Result<bool> {
        let Some(routine) = &turn.routine else {
            return Ok(false);
        };
        self.db
            .lock()
            .prepare_cached(&format!(
                "SELECT EXISTS (SELECT 1 FROM entry WHERE {OF_A_RUN} AND group_id = ?1 AND seq > ?2
                     AND state = 'done' AND text IS NOT NULL
                     AND json_extract(routine_json, '$.id') = ?3)"
            ))?
            .query_row(params![turn.group_id, turn.seq, routine.id], |row| {
                row.get(0)
            })
    }
}
