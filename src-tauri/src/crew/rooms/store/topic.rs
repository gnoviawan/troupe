//! A new topic in a group. The message with the mark begins it, so nothing else
//! has to be kept: a message that is taken back takes its line along. A turn is
//! of the topic of the message it goes back to, also when it runs much later.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::context::seen;
use super::{read_posted, By, Posted, Result, RoomStore};
use crate::crew::rooms::model::Turn;

/// The message that began a topic.
#[derive(Debug, Clone, Copy)]
pub(super) struct Topic {
    seq: i64,
    pub(super) posted_rev: i64,
}

/// The topic of `turn`. `None` before the first one, and outside a group.
pub(super) fn topic_of(db: &Connection, turn: &Turn) -> Result<Option<Topic>> {
    db.query_row(
        "SELECT seq, posted_rev FROM entry
         WHERE group_id = ?1 AND new_topic AND posted_rev IS NOT NULL
         AND seq <= (SELECT seq FROM entry WHERE id = ?2)
         ORDER BY seq DESC LIMIT 1",
        params![turn.group_id, turn.request_id],
        |row| {
            Ok(Topic {
                seq: row.get(0)?,
                posted_rev: row.get(1)?,
            })
        },
    )
    .optional()
}

/// The seq of the message that began the newest topic of the group, 0 without one.
const NEWEST: &str = "(SELECT COALESCE(MAX(seq), 0) FROM entry
     WHERE group_id = ?1 AND new_topic AND posted_rev IS NOT NULL)";

impl RoomStore {
    /// The new chat of a running turn stopped a command that was left running in
    /// the one before it.
    pub fn stopped_commands(&self, id: &str) -> Result<Option<Turn>> {
        self.change(id, "commands_stopped = 1", "state = 'running'", &[])
    }

    /// The message that began the group's newest topic.
    pub fn newest_topic(&self, group: &str) -> Result<Option<String>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT id FROM entry
             WHERE group_id = ?1 AND new_topic AND posted_rev IS NOT NULL
             ORDER BY seq DESC LIMIT 1",
        )?;
        query.query_row([group], |row| row.get(0)).optional()
    }

    /// Whether `chat` has a turn of the group's newest topic.
    pub fn is_in_newest_topic(&self, group: &str, chat: &str) -> Result<bool> {
        let sql = format!(
            "SELECT EXISTS (SELECT 1 FROM entry AS took
                 JOIN entry AS request ON request.id = took.request_id
                 WHERE took.group_id = ?1 AND took.chat_id = ?2
                 AND took.chat_turn_id IS NOT NULL AND took.follows IS NULL
                 AND request.seq >= {NEWEST})"
        );
        let db = self.db.lock();
        let mut query = db.prepare_cached(&sql)?;
        query.query_row(params![group, chat], |row| row.get(0))
    }

    /// How many messages people wrote in the group since its newest topic began.
    pub fn written_in_topic(&self, group: &str) -> Result<usize> {
        let sql = format!(
            "SELECT COUNT(*) FROM entry
             WHERE group_id = ?1 AND kind = 'message' AND routine_json IS NULL
             AND seq >= {NEWEST}"
        );
        let db = self.db.lock();
        let mut query = db.prepare_cached(&sql)?;
        let written: i64 = query.query_row([group], |row| row.get(0))?;
        Ok(usize::try_from(written).unwrap_or(usize::MAX))
    }

    /// Whether `chat` has turns of the group, and all of them are from before the
    /// topic of `turn`. Late work says nothing: it goes on with one of them.
    pub fn is_before_topic(&self, turn: &Turn, chat: &str) -> Result<bool> {
        let db = self.db.lock();
        let Some(topic) = topic_of(&db, turn)? else {
            return Ok(false);
        };
        db.query_row(
            "SELECT COUNT(*) > 0 AND COALESCE(MAX(request.seq), 0) < ?3
             FROM entry AS took LEFT JOIN entry AS request ON request.id = took.request_id
             WHERE took.group_id = ?1 AND took.chat_id = ?2 AND took.chat_turn_id IS NOT NULL
             AND took.follows IS NULL",
            params![turn.group_id, chat, topic.seq],
            |row| row.get(0),
        )
    }

    /// What was said last before the topic of `turn`, the oldest first, for a
    /// `chat` that has no turn of the group yet. `None` when it has one, or when
    /// the group has no topic.
    pub fn last_before_topic(&self, turn: &Turn, chat: &str) -> Result<Option<Vec<(By, String)>>> {
        let db = self.db.lock();
        let Some(topic) = topic_of(&db, turn)? else {
            return Ok(None);
        };
        if seen(&db, turn, chat)? > 0 {
            return Ok(None);
        }
        let said = |row: &Row<'_>| Ok((row.get::<_, i64>("posted_rev")?, read_posted(row)?));
        let written = db
            .query_row(
                "SELECT * FROM entry WHERE group_id = ?1 AND kind = 'message' AND seq < ?2
                 ORDER BY seq DESC LIMIT 1",
                params![turn.group_id, topic.seq],
                said,
            )
            .optional()?;
        // An answer that came after the line still belongs above it.
        let answered = db
            .query_row(
                "SELECT * FROM entry AS answer WHERE group_id = ?1 AND state = 'done'
                 AND text IS NOT NULL AND posted_rev < ?3
                 AND (SELECT seq FROM entry WHERE id = answer.request_id) < ?2
                 ORDER BY posted_rev DESC LIMIT 1",
                params![turn.group_id, topic.seq, turn.start_rev],
                said,
            )
            .optional()?;
        let mut last: Vec<_> = written.into_iter().chain(answered).collect();
        last.sort_by_key(|(rev, _)| *rev);
        let by = |posted: Posted| {
            let by = match posted.member {
                Some(member) if member.id == turn.member_id => By::Itself,
                Some(member) => By::Teammate(member.name),
                None if posted.by_routine => By::Routine,
                None if posted.of_ai => By::Card,
                None => By::User,
            };
            (by, posted.text)
        };
        Ok(Some(
            last.into_iter().map(|(_, posted)| by(posted)).collect(),
        ))
    }
}

#[cfg(test)]
#[path = "topic_tests.rs"]
mod tests;
