//! Messages that name nobody and that everyone in the group hears. Each member
//! decides by itself whether to answer, and the host sees to it that somebody
//! does: when nobody took the message, one member gets an ordinary turn on it.
//!
//! The message keeps that an answer is due until it is known who takes it. That
//! mark goes in the transaction that queues the ordinary turn, so there is one
//! for a message, also when the host stops in between.

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use super::{insert_turn, read_turn, read_turn_row, NewTurn, Result, RoomStore, Target, Turn};

/// Whether the message `?1` has an answer, or somebody at work on one.
const IS_TAKEN: &str = "EXISTS (
     SELECT 1 FROM entry AS turn WHERE turn.request_id = ?1 AND turn.kind = 'turn'
     AND turn.cause = 'message' AND turn.follows IS NULL AND NOT turn.quiet
     AND (turn.state = 'done' OR turn.reason IS 'still_working'
         OR EXISTS (SELECT 1 FROM entry AS handed WHERE handed.from_turn_id = turn.id
             AND handed.state <> 'refused')))";

fn is_taken(db: &Connection, message: &str) -> Result<bool> {
    db.query_row(&format!("SELECT {IS_TAKEN}"), params![message], |row| {
        row.get(0)
    })
}

/// Who got a message that everyone was to hear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadBy {
    Everyone,
    /// The others had no time for it.
    Some,
    Nobody,
}

/// A person stopped an answer to the message `id`, so nobody has to give one.
pub(super) fn is_let_be(tx: &Transaction<'_>, id: &str) -> Result<()> {
    tx.prepare_cached("UPDATE entry SET answer_due = 0 WHERE id = ?1 AND answer_due = 1")?
        .execute(params![id])
        .map(|_| ())
}

impl RoomStore {
    /// A person can read words of the running turn `id`.
    pub fn spoke(&self, id: &str) -> Result<()> {
        self.db
            .lock()
            .prepare_cached("UPDATE entry SET spoke = 1 WHERE id = ?1 AND NOT spoke")?
            .execute(params![id])
            .map(|_| ())
    }

    /// The running turn `id` left something a person should see: it asked them,
    /// made a file, or changed something they keep an eye on.
    pub fn did_more(&self, id: &str) -> Result<()> {
        self.db
            .lock()
            .prepare_cached(
                "UPDATE entry SET did_more = 1 WHERE id = ?1 AND state = 'running' AND NOT did_more",
            )?
            .execute(params![id])
            .map(|_| ())
    }

    /// The member of the turn `id` used a tool. Clients hear of it with the next change
    /// of the turn, its end at the latest.
    pub fn used_a_tool(&self, id: &str) -> Result<()> {
        self.db
            .lock()
            .prepare_cached("UPDATE entry SET worked = 1 WHERE id = ?1 AND NOT worked")?
            .execute(params![id])
            .map(|_| ())
    }

    /// [`is_let_be`], when nothing of the message was open any more.
    pub fn let_be(&self, message: &str) -> Result<()> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        is_let_be(&tx, message)?;
        tx.commit()
    }

    /// Whether it is not known yet who takes the message `id`.
    pub fn is_answer_due(&self, id: &str) -> Result<bool> {
        self.db.lock().query_row(
            "SELECT EXISTS (SELECT 1 FROM entry WHERE id = ?1 AND answer_due = 1)",
            params![id],
            |row| row.get(0),
        )
    }

    /// Keeps whether the member of the turn `id` is told that its reaction alone ends
    /// the matter.
    pub fn set_ends_it(&self, id: &str, ends_it: bool) -> Result<()> {
        self.db
            .lock()
            .prepare_cached("UPDATE entry SET ends_it = ?2 WHERE id = ?1")?
            .execute(params![id, ends_it])
            .map(|_| ())
    }

    /// The text of the message `id`, when who was told that its reaction ends the matter
    /// reacted, and every other turn on it ended by itself. One that failed, or that the
    /// member did not get, may be the one that the message was for.
    pub fn ended_by_reaction(&self, id: &str) -> Result<Option<String>> {
        self.db
            .lock()
            .query_row(
                "SELECT text FROM entry AS message WHERE id = ?1 AND kind = 'message'
                 AND EXISTS (SELECT 1 FROM entry AS turn WHERE turn.request_id = message.id
                     AND turn.may_pass AND turn.ends_it AND turn.reaction IS NOT NULL)
                 AND NOT EXISTS (SELECT 1 FROM entry AS turn WHERE turn.request_id = message.id
                     AND turn.may_pass AND turn.state <> 'done')",
                params![id],
                |row| row.get(0),
            )
            .optional()
    }

    /// The turns of the members who heard a message that is over for all of them
    /// and that is not known to be taken, the oldest message first.
    pub fn heard_by_all(&self) -> Result<Vec<Vec<Turn>>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT turn.* FROM entry AS message
             JOIN entry AS turn ON turn.request_id = message.id AND turn.may_pass
             WHERE message.answer_due = 1 AND message.kind = 'message'
             AND NOT EXISTS (SELECT 1 FROM entry AS open WHERE open.request_id = message.id
                 AND open.may_pass AND open.state IN ('queued', 'running'))
             ORDER BY message.seq, turn.seq",
        )?;
        let turns = query
            .query_map([], read_turn_row)?
            .collect::<Result<Vec<_>>>()?;
        let mut messages: Vec<Vec<Turn>> = Vec::new();
        for turn in turns {
            match messages.last_mut() {
                Some(same) if same.iter().all(|one| one.request_id == turn.request_id) => {
                    same.push(turn);
                }
                _ => messages.push(vec![turn]),
            }
        }
        Ok(messages)
    }

    /// Has `member` answer the message of `heard` when nobody took it. Answers the
    /// queued turn. It waits no longer than one that was sent with the message.
    pub fn queue_answer(&self, heard: &Turn, member: Option<Target>) -> Result<Option<Turn>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let message = heard.request_id.as_str();
        let is_due = tx.execute(
            "UPDATE entry SET answer_due = 0 WHERE id = ?1 AND answer_due = 1",
            params![message],
        )? > 0;
        let group = heard.group_id.as_deref();
        let member = member.filter(|_| is_due);
        let queued = match group.zip(member) {
            Some((group, member)) if !is_taken(&tx, message)? => {
                let turn = NewTurn::on_message(group, message, member);
                let id = insert_turn(&tx, &turn, heard.created_at)?;
                read_turn(&tx, &id)?
            }
            _ => None,
        };
        tx.commit()?;
        Ok(queued)
    }

    /// Whether the member of `turn` is on another message that the whole group heard,
    /// since `began` at the earliest, and has done nothing but read and write.
    pub fn decides_on_another(&self, turn: &Turn, began: i64) -> Result<bool> {
        self.db.lock().query_row(
            "SELECT EXISTS (SELECT 1 FROM entry AS busy
                 WHERE busy.state = 'running' AND busy.group_id = ?1 AND busy.member_id = ?2
                 AND busy.id <> ?3 AND busy.cause = 'message' AND busy.follows IS NULL
                 AND NOT busy.did_more AND COALESCE(busy.started_at, ?4) >= ?4
                 AND EXISTS (SELECT 1 FROM entry AS heard
                     WHERE heard.request_id = busy.request_id AND heard.may_pass))",
            params![turn.group_id, turn.member_id, turn.id, began],
            |row| row.get(0),
        )
    }

    /// Whether a person's message that names the member of `turn` waits for it in the
    /// same group.
    pub fn is_named_next(&self, turn: &Turn) -> Result<bool> {
        self.db.lock().query_row(
            "SELECT EXISTS (SELECT 1 FROM entry AS named
                 WHERE named.state = 'queued' AND named.group_id = ?1 AND named.member_id = ?2
                 AND named.cause = 'message' AND named.routine_json IS NULL
                 AND NOT EXISTS (SELECT 1 FROM entry AS heard
                     WHERE heard.request_id = named.request_id AND heard.may_pass))",
            params![turn.group_id, turn.member_id],
            |row| row.get(0),
        )
    }

    /// Who got the message `id`, of those who were to hear it.
    pub fn who_read(&self, id: &str) -> Result<ReadBy> {
        let (all, got): (i64, i64) = self.db.lock().query_row(
            "SELECT COUNT(*), COUNT(chat_turn_id) FROM entry WHERE request_id = ?1 AND may_pass",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(match got {
            0 => ReadBy::Nobody,
            got if got == all => ReadBy::Everyone,
            _ => ReadBy::Some,
        })
    }

    /// Whether `turn` has to answer because everyone who heard its message passed.
    pub fn has_to_answer(&self, turn: &Turn) -> Result<bool> {
        if turn.may_pass {
            return Ok(false);
        }
        self.db.lock().query_row(
            &format!(
                "SELECT NOT {IS_TAKEN} AND EXISTS (
                     SELECT 1 FROM entry WHERE request_id = ?1 AND kind = 'turn' AND may_pass)"
            ),
            params![turn.request_id],
            |row| row.get(0),
        )
    }
}

#[cfg(test)]
#[path = "hearing_tests.rs"]
mod tests;
