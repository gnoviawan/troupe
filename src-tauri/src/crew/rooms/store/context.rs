//! What a turn is told besides its own request: what its member has not read in
//! the group yet, who else was asked, and where the same work was tried before.

use rusqlite::{params, Connection, OptionalExtension};

use super::{read_posted, Posted, Result, RoomStore};
use crate::crew::rooms::model::{Cause, Turn};

/// What was posted in a group since a member last had a turn there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Missed {
    /// The newest of it, oldest first.
    pub posted: Vec<Posted>,
    /// How much there is in all.
    pub total: usize,
}

/// Another member that the same message went to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The turn that answers it.
    pub turn: String,
    pub name: String,
    /// `None` when it had not answered as the asking turn started.
    pub answer: Option<Read>,
}

/// Whether a member knows something that was posted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// An earlier turn of its chat could tell it.
    Before,
    /// It is part of what the member [`Missed`].
    NotYet,
}

/// The `start_rev` of the last turn before `turn` that its member's chat took
/// in the group: what was posted until then is in that chat.
fn seen(db: &Connection, turn: &Turn) -> Result<i64> {
    db.query_row(
        "SELECT COALESCE(MAX(start_rev), 0) FROM entry
         WHERE group_id = ?1 AND member_id = ?2 AND hire = ?3 AND id <> ?4
         AND chat_turn_id IS NOT NULL",
        params![turn.group_id, turn.member_id, turn.hire, turn.id],
        |row| row.get(0),
    )
}

impl RoomStore {
    /// What was posted in the group of `turn`, which was claimed, since its
    /// member last had a turn there, with the newest `limit` of it. The message
    /// it answers, those it still has to answer, its own replies and those the
    /// turn reports anyway are left out.
    pub fn recent(&self, turn: &Turn, limit: usize) -> Result<Missed> {
        const MISSED: &str = "FROM entry
             WHERE group_id = ?1 AND posted_rev > ?2 AND posted_rev < ?3 AND id <> ?4
             AND ((kind = 'message' AND id NOT IN (
                       SELECT request_id FROM entry WHERE member_id = ?5 AND state = 'queued'))
                  OR (state = 'done' AND text IS NOT NULL AND member_id <> ?5
                      AND id NOT IN (
                          WITH RECURSIVE told(id) AS (
                              SELECT id FROM entry WHERE request_id = ?7 AND reported_to = ?6
                              UNION SELECT entry.id FROM entry
                                  JOIN told ON entry.from_turn_id = told.id
                                  WHERE entry.cause = 'replies'
                          )
                          SELECT id FROM told)))";
        let db = self.db.lock();
        let seen = seen(&db, turn)?;
        // Only a turn on a message has it in its own text.
        let answers = match turn.cause {
            Cause::Message => turn.request_id.as_str(),
            _ => "",
        };
        let total = db.query_row(
            &format!("SELECT COUNT(*) {MISSED}"),
            params![
                turn.group_id,
                seen,
                turn.start_rev,
                answers,
                turn.member_id,
                turn.id,
                turn.request_id
            ],
            |row| row.get(0),
        )?;
        let mut query = db.prepare_cached(&format!(
            "SELECT * {MISSED} ORDER BY posted_rev DESC LIMIT ?8"
        ))?;
        let mut posted = query
            .query_map(
                params![
                    turn.group_id,
                    seen,
                    turn.start_rev,
                    answers,
                    turn.member_id,
                    turn.id,
                    turn.request_id,
                    i64::try_from(limit).unwrap_or(i64::MAX)
                ],
                read_posted,
            )?
            .collect::<Result<Vec<_>>>()?;
        posted.reverse();
        Ok(Missed { posted, total })
    }

    /// The other members that the message of `turn`, which was claimed, went
    /// to, in the order they were asked. One whose turn failed, was stopped or
    /// said nothing is left out.
    pub fn also_asked(&self, turn: &Turn) -> Result<Vec<Asked>> {
        if turn.cause != Cause::Message {
            return Ok(Vec::new());
        }
        let db = self.db.lock();
        let seen = seen(&db, turn)?;
        let mut query = db.prepare_cached(
            "SELECT id, member_name, posted_rev FROM entry
             WHERE request_id = ?1 AND cause = 'message' AND member_id <> ?2
             AND (state IN ('queued', 'running') OR (state = 'done' AND text IS NOT NULL))
             ORDER BY seq",
        )?;
        let asked = query
            .query_map(params![turn.request_id, turn.member_id], |row| {
                let posted: Option<i64> = row.get("posted_rev")?;
                Ok(Asked {
                    turn: row.get("id")?,
                    name: row.get("member_name")?,
                    answer: posted.filter(|rev| *rev < turn.start_rev).map(|rev| {
                        if rev > seen {
                            Read::NotYet
                        } else {
                            Read::Before
                        }
                    }),
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        Ok(asked)
    }

    /// The chat that took the newest try before `turn`. `None` when no chat
    /// has the work yet.
    pub fn tried_in(&self, turn: &Turn) -> Result<Option<String>> {
        let chat = self
            .db
            .lock()
            .query_row(
                "WITH RECURSIVE tried(id) AS (
                     SELECT ?1
                     UNION SELECT entry.retry_of FROM entry JOIN tried ON entry.id = tried.id)
                 SELECT chat_id FROM entry WHERE id IN (SELECT id FROM tried)
                 AND chat_turn_id IS NOT NULL ORDER BY seq DESC LIMIT 1",
                params![turn.retry_of],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(chat.flatten())
    }
}
