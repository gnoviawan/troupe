//! Taking a message back: it leaves the group with the turns that wait on it,
//! unless a teammate may have read it. One transaction decides, so a turn that
//! starts in the same moment either has read the message or never hears of it.

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use super::ending::ends_at;
use super::{next_rev, read_turn_row, unseen, PostedBy, Result, RoomStore};
use crate::crew::rooms::model::{Turn, TurnState};

/// Kept in place of a message that was taken back, without its text and its
/// group. The command that sent it finds it here and does not post it again.
const TAKEN_BACK: &str = "taken_back";

/// What became of a message somebody wants back.
#[derive(Debug, Clone, PartialEq)]
pub enum TakeBack {
    /// It is gone, with these turns, which never started and are over. None
    /// are left when it was taken back before.
    Gone(Vec<Turn>),
    /// It stays: these members were given it, in the order they were asked.
    Read(Vec<PostedBy>),
    /// The group has no such message.
    Unknown,
}

impl RoomStore {
    /// Takes the message `id` of `group` out of the conversation, or answers
    /// who has read it. Asked again it answers the same.
    pub fn take_back(&self, group: &str, id: &str, now: i64) -> Result<TakeBack> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let posted: Option<i64> = tx
            .query_row(
                "SELECT COALESCE(posted_rev, rev) FROM entry
                 WHERE id = ?1 AND kind = 'message' AND group_id = ?2",
                params![id, group],
                |row| row.get(0),
            )
            .optional()?;
        let Some(posted) = posted else {
            return Ok(if is_tombstone(&tx, "id", id)? {
                TakeBack::Gone(Vec::new())
            } else {
                TakeBack::Unknown
            });
        };
        let readers = readers(&tx, group, id, posted)?;
        if !readers.is_empty() {
            return Ok(TakeBack::Read(readers));
        }
        let turns = end_turns(&tx, id, ends_at(&tx, Some(group), now)?)?;
        tx.execute(
            "UPDATE entry SET kind = ?2, rev = ?3, group_id = NULL, text = NULL,
                 mentions_json = NULL, files_json = NULL, only_files = 0, posted_rev = NULL,
                 answer_due = 0
             WHERE id = ?1",
            params![id, TAKEN_BACK, next_rev(&tx)?],
        )?;
        unseen::taken_back(&tx, id)?;
        tx.commit()?;
        Ok(TakeBack::Gone(turns))
    }

    /// Whether the message that `command` posted was taken back.
    pub fn is_taken_back(&self, command: &str) -> Result<bool> {
        is_tombstone(&self.db.lock(), "command_id", command)
    }
}

fn is_tombstone(db: &Connection, column: &str, value: &str) -> Result<bool> {
    db.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM entry WHERE {column} = ?1 AND kind = ?2)"),
        params![value, TAKEN_BACK],
        |row| row.get(0),
    )
}

/// Who may know the message: every member with a turn that started after it was
/// posted, on this message or on another, because a turn is told what is new in
/// the group ([`RoomStore::recent`]). A member who still has this message to
/// answer for the first time was not told it with anything else. A turn that
/// began and then failed counts, also when its chat may not have got it: nobody
/// can tell. One that ended before it began does not.
fn readers(tx: &Transaction<'_>, group: &str, message: &str, posted: i64) -> Result<Vec<PostedBy>> {
    let mut query = tx.prepare_cached(
        "SELECT member_id, member_name FROM entry
         WHERE group_id = ?1 AND kind = 'turn' AND start_rev > ?2
         AND (state = 'running' OR (state <> 'queued' AND started_at IS NOT NULL))
         AND member_id NOT IN (
             SELECT member_id FROM entry
             WHERE request_id = ?3 AND kind = 'turn' AND state = 'queued'
             AND cause = 'message' AND retry_of IS NULL)
         GROUP BY member_id ORDER BY MIN(seq)",
    )?;
    let readers = query
        .query_map(params![group, posted, message], |row| {
            Ok(PostedBy {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect();
    readers
}

/// Deletes the turns on the message `id`, none of which started. Answers them
/// as stopped, for clients that only know changed turns.
fn end_turns(tx: &Transaction<'_>, id: &str, ended_at: i64) -> Result<Vec<Turn>> {
    let mut turns = tx
        .prepare_cached("SELECT * FROM entry WHERE request_id = ?1 AND kind = 'turn' ORDER BY seq")?
        .query_map(params![id], read_turn_row)?
        .collect::<Result<Vec<_>>>()?;
    for turn in &mut turns {
        turn.rev = next_rev(tx)?;
        turn.state = TurnState::Stopped;
        turn.waiting = None;
        turn.waits_for = None;
        turn.working = None;
        turn.apps_wait = false;
        turn.finished_at = turn.finished_at.or(Some(ended_at));
    }
    tx.execute(
        "DELETE FROM entry WHERE request_id = ?1 AND kind = 'turn'",
        params![id],
    )?;
    Ok(turns)
}

#[cfg(test)]
#[path = "take_back_tests.rs"]
mod tests;
