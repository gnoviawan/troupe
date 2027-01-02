//! What a turn is told besides its own request: what its member has not read in
//! the group yet, who else was asked, and where the same work was tried before.
//! It goes by the chat that gets the turn. A new chat knows nothing, whatever
//! the member did in the one before.

use rusqlite::{params, Connection, OptionalExtension};

use super::topic::topic_of;
use super::{reaction, read_posted, read_turn_row, Posted, Reacted, Result, RoomStore};
use crate::crew::rooms::model::{Cause, Turn};

/// What was posted in a group since a chat last had a turn there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Missed {
    /// The newest of it, oldest first.
    pub posted: Vec<Posted>,
    /// How much there is in all.
    pub total: usize,
    /// Who reacted since then and wrote nothing.
    pub reacted: Vec<Reacted>,
}

/// Another member that the same message went to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The turn that answers it.
    pub turn: String,
    pub member: String,
    pub name: String,
    /// `None` when it had not answered as the asking turn started.
    pub answer: Option<Read>,
}

/// Whether a member knows something that was posted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// An earlier turn of the same chat could tell it.
    Before,
    /// It is part of what the member [`Missed`].
    NotYet,
}

/// The `start_rev` of the last turn before `turn` that `chat` took in the
/// group: what was posted until then is in that chat.
pub(super) fn seen(db: &Connection, turn: &Turn, chat: &str) -> Result<i64> {
    db.query_row(
        "SELECT COALESCE(MAX(start_rev), 0) FROM entry
         WHERE group_id = ?1 AND member_id = ?2 AND hire = ?3 AND id <> ?4
         AND chat_turn_id IS NOT NULL AND chat_id = ?5",
        params![turn.group_id, turn.member_id, turn.hire, turn.id, chat],
        |row| row.get(0),
    )
}

/// See [`RoomStore::goes_on_with`].
fn goes_on_with(db: &Connection, turn: &Turn, chat: &str) -> Result<Option<Turn>> {
    if turn.cause == Cause::Cap {
        // It follows from no single turn, but from the message itself.
        let is_told: bool = db.query_row(
            "SELECT EXISTS (SELECT 1 FROM entry WHERE request_id = ?1 AND cause = 'message'
                 AND chat_turn_id IS NOT NULL AND chat_id = ?2)",
            params![turn.request_id, chat],
            |row| row.get(0),
        )?;
        return Ok((!is_told).then(|| turn.clone()));
    }
    if !matches!(turn.cause, Cause::Replies | Cause::Continue) {
        return Ok(None);
    }
    let mut query = db.prepare_cached(
        "WITH RECURSIVE up(id) AS (
             SELECT ?1
             UNION SELECT entry.from_turn_id FROM entry JOIN up ON entry.id = up.id
                 WHERE entry.cause IN ('replies', 'continue'))
         SELECT * FROM entry WHERE id IN (SELECT id FROM up) ORDER BY seq",
    )?;
    let work = query
        .query_map(params![turn.from_turn_id], read_turn_row)?
        .collect::<Result<Vec<_>>>()?;
    let is_here =
        |turn: &Turn| turn.chat_turn_id.is_some() && turn.chat_id.as_deref() == Some(chat);
    if work.iter().any(is_here) {
        return Ok(None);
    }
    Ok(work.into_iter().next())
}

impl RoomStore {
    /// What was posted in the group of `turn`, which was claimed and goes to
    /// `chat`, since that chat last had a turn there, with the newest `limit` of
    /// it. Left out are the message it answers or goes on with, those its member
    /// still has to answer, the member's own replies in this chat, and the
    /// replies the turn reports anyway. A message that waited for the member while
    /// that chat had its last turn, and was let go then, comes now. After a new topic
    /// a chat hears only what was posted since.
    pub fn recent(&self, turn: &Turn, chat: &str, limit: usize) -> Result<Missed> {
        const MISSED: &str = "FROM entry
             WHERE group_id = ?1 AND posted_rev < ?3 AND id <> ?4 AND posted_rev > ?10
             AND (posted_rev > ?2 OR id IN (
                 SELECT request_id FROM entry WHERE group_id = ?1 AND member_id = ?5 AND quiet
                 AND may_pass AND chat_turn_id IS NULL AND rev > ?2))
             AND ((kind = 'message' AND id NOT IN (
                       SELECT request_id FROM entry WHERE member_id = ?5 AND state = 'queued'))
                  OR (state = 'done' AND text IS NOT NULL
                      AND (member_id <> ?5 OR (hire = ?8 AND chat_id IS NOT ?9))
                      AND id NOT IN (
                          WITH RECURSIVE told(id) AS (
                              SELECT id FROM entry WHERE request_id = ?7 AND reported_to = ?6
                              UNION SELECT entry.id FROM entry
                                  JOIN told ON entry.from_turn_id = told.id
                                  WHERE entry.cause = 'replies'
                          )
                          SELECT id FROM told)))";
        let db = self.db.lock();
        let topic = topic_of(&db, turn)?;
        let before_topic = topic.map_or(0, |topic| topic.posted_rev - 1);
        let seen = seen(&db, turn, chat)?.max(before_topic);
        // Only a turn on a message has it in its own text, and one that goes on
        // with that in a chat without it.
        let has_message = match turn.cause {
            Cause::Message => true,
            _ => goes_on_with(&db, turn, chat)?.is_some_and(|work| work.cause != Cause::Handoff),
        };
        let answers = if has_message {
            turn.request_id.as_str()
        } else {
            ""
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
                turn.request_id,
                turn.hire,
                chat,
                before_topic
            ],
            |row| row.get(0),
        )?;
        let mut query = db.prepare_cached(&format!(
            "SELECT * {MISSED} ORDER BY posted_rev DESC LIMIT ?11"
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
                    turn.hire,
                    chat,
                    before_topic,
                    i64::try_from(limit).unwrap_or(i64::MAX)
                ],
                read_posted,
            )?
            .collect::<Result<Vec<_>>>()?;
        posted.reverse();
        for posted in &mut posted {
            posted.is_own = posted
                .member
                .as_ref()
                .is_some_and(|by| by.id == turn.member_id);
        }
        let reacted = reaction::since(&db, turn, seen, before_topic)?;
        Ok(Missed {
            posted,
            total,
            reacted,
        })
    }

    /// The other members that the message of `turn`, which was claimed and goes
    /// to `chat`, went to, in the order they were asked. One whose turn failed,
    /// was stopped or said nothing is left out, and so is late work.
    pub fn also_asked(&self, turn: &Turn, chat: &str) -> Result<Vec<Asked>> {
        if turn.cause != Cause::Message {
            return Ok(Vec::new());
        }
        let db = self.db.lock();
        let seen = seen(&db, turn, chat)?;
        let mut query = db.prepare_cached(
            "SELECT id, member_id, member_name, posted_rev FROM entry
             WHERE request_id = ?1 AND cause = 'message' AND follows IS NULL AND member_id <> ?2
             AND (state IN ('queued', 'running') OR (state = 'done' AND text IS NOT NULL))
             ORDER BY seq",
        )?;
        let asked = query
            .query_map(params![turn.request_id, turn.member_id], |row| {
                let posted: Option<i64> = row.get("posted_rev")?;
                Ok(Asked {
                    turn: row.get("id")?,
                    member: row.get("member_id")?,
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

    /// The first turn of the work that `turn` goes on with, for a `chat` that
    /// has none of it. `None` when it has, or when `turn` begins the work.
    pub fn goes_on_with(&self, turn: &Turn, chat: &str) -> Result<Option<Turn>> {
        goes_on_with(&self.db.lock(), turn, chat)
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
