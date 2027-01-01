//! How far each group was read. One mark for all devices, as chats have it
//! (`web::chat_reads`), but kept in the store: a point in the `rev` order,
//! which only moves forward.
//!
//! What can be unread is what a member said, or that a turn failed. Both get
//! their `posted_rev` when the turn ends. A person's own message is never
//! unread, and moves the mark ([`wrote`]).

use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};

use super::{Result, RoomStore};

/// The turns a person reads: an answer, or that there is none because the turn
/// failed. Not one that was stopped, refused, or ended without words, and none
/// that is quiet. The same as [`said_rev`].
const SAID: &str = "kind = 'turn' AND NOT quiet
     AND ((state = 'done' AND text IS NOT NULL) OR state = 'failed')";

/// The turns of which a person hears later: the answer that told of a job, and
/// the rounds of it, while its member goes on by itself. The end of the job, or
/// that it stands still, is one thing to read for all of them. What the member
/// answers in between is no turn of the job and is unread at once.
const TOLD_LATER: &str = "EXISTS (SELECT 1 FROM work WHERE work.state IN ('working', 'waiting')
     AND (work.id = entry.work_id
         OR json_extract(work.work_json, '$.turnId') = entry.chat_turn_id))";

/// How far a group was read, and up to where there is something to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReadMark {
    /// Everything up to this `rev` was read.
    pub read_rev: i64,
    /// The newest thing a member said. 0 when there is none.
    pub said_rev: i64,
}

impl ReadMark {
    #[must_use]
    pub const fn is_unread(self) -> bool {
        self.said_rev > self.read_rev
    }
}

impl RoomStore {
    pub fn read_mark(&self, group: &str) -> Result<ReadMark> {
        if self.is_hidden(group) {
            return Ok(ReadMark::default());
        }
        let db = self.db.lock();
        let said_rev = db
            .prepare_cached(&format!(
                "SELECT COALESCE(MAX(posted_rev), 0) FROM entry
                 WHERE group_id = ?1 AND {SAID} AND NOT {TOLD_LATER}"
            ))?
            .query_row(params![group], |row| row.get(0))?;
        Ok(ReadMark {
            read_rev: read_rev(&db, group)?,
            said_rev,
        })
    }

    /// A person has read `group` up to `rev`. Answers the mark as it stands,
    /// and whether it moved: an older `rev` changes nothing. Nobody has read
    /// what is not there yet, so it stops at the newest thing posted.
    pub fn mark_read(&self, group: &str, rev: i64) -> Result<(i64, bool)> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let newest: i64 = tx.query_row(
            "SELECT COALESCE(MAX(posted_rev), 0) FROM entry WHERE group_id = ?1",
            params![group],
            |row| row.get(0),
        )?;
        let was = read_rev(&tx, group)?;
        let to = rev.min(newest);
        if to <= was {
            return Ok((was, false));
        }
        set(&tx, group, to)?;
        tx.commit()?;
        Ok((to, true))
    }
}

/// The `rev` a person has read once they read what the turn in `row` said, see
/// [`Turn::said_rev`](crate::crew::rooms::model::Turn::said_rev).
pub(super) fn said_rev(row: &Row<'_>) -> Result<Option<i64>> {
    let state: Option<String> = row.get("state")?;
    let is_said = match state.as_deref() {
        Some("done") => !matches!(row.get_ref("text")?, ValueRef::Null),
        Some("failed") => true,
        _ => false,
    };
    if is_said && !row.get::<_, bool>("quiet")? {
        row.get("posted_rev")
    } else {
        Ok(None)
    }
}

fn read_rev(db: &Connection, group: &str) -> Result<i64> {
    let kept = db
        .prepare_cached("SELECT read_rev FROM group_read WHERE group_id = ?1")?
        .query_row(params![group], |row| row.get(0))
        .optional()?;
    Ok(kept.unwrap_or(0))
}

fn set(tx: &Transaction<'_>, group: &str, rev: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO group_read (group_id, read_rev) VALUES (?1, ?2)
         ON CONFLICT (group_id) DO UPDATE SET read_rev = MAX(read_rev, excluded.read_rev)",
        params![group, rev],
    )?;
    Ok(())
}

/// A person posted the message `id` in `group`. Who answers has read what was
/// there.
pub(super) fn wrote(tx: &Transaction<'_>, group: &str, id: &str) -> Result<()> {
    let posted: i64 = tx.query_row(
        "SELECT posted_rev FROM entry WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )?;
    set(tx, group, posted)
}

/// `group` is gone. One made later with the same id begins anew.
pub(super) fn forget(db: &Connection, group: &str) -> Result<()> {
    db.execute("DELETE FROM group_read WHERE group_id = ?1", params![group])?;
    Ok(())
}

#[cfg(test)]
#[path = "read_mark_tests.rs"]
mod tests;
