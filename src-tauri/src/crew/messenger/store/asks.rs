//! What the crew asked the person, from the message that tells it to what that
//! message says in the end.
//!
//! It is told once, together with what its buttons do. Once it is over, every
//! message that asked it says so. A message that was on its way meanwhile is
//! changed the moment it arrives.

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::super::{Button, Does, MessageRef, Out};
use super::outbox::{add_out, offer_in};
use super::{from_json, json, About, MessengerStore, Parcel, PressFor, Result, Say};

/// What is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Asks {
    Request,
    /// Buttons or a message answer it.
    Question,
    /// It is only told that somebody waits. Its answer is given in Troupe.
    InTroupe,
    /// Somebody waits in a group that keeps to itself. One message stands for
    /// all of them.
    InPrivate,
}

/// Something to ask the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// Of the request or the question.
    pub id: String,
    pub asks: Asks,
    /// Without buttons.
    pub out: Out,
    /// The answers, as what stands on them and what they do.
    pub answers: Vec<(String, PressFor)>,
    /// The button after those, which opens an address.
    pub opens: Option<(String, String)>,
    /// Whom an answer to the message is for.
    pub to: Option<String>,
    pub turn_id: Option<String>,
}

impl Ask {
    /// The whole message, with a code for each of its answers.
    pub fn message(&self, codes: Vec<String>) -> Out {
        let answers = self.answers.iter().zip(codes);
        let presses = answers.map(|((words, _), code)| Button {
            words: words.clone(),
            does: Does::Press(code.into()),
        });
        let opens = self.opens.iter().map(|(words, link)| Button {
            words: words.clone(),
            does: Does::Open(link.as_str().into()),
        });
        Out {
            buttons: presses.chain(opens).collect(),
            ..self.out.clone()
        }
    }
}

/// Something that was told and may wait for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub id: String,
    pub asks: Asks,
    /// The message, without its buttons. `None` when nobody needs it any more.
    pub out: Option<Out>,
    pub is_over: bool,
}

impl MessengerStore {
    /// Tells `ask`, with a code for each answer. `false` when it was told
    /// before.
    pub fn ask(&self, ask: &Ask, now: i64) -> Result<bool> {
        self.in_one_step(|tx| {
            let is_new = tx.execute(
                "INSERT OR IGNORE INTO asked (id, asks, at, told) VALUES (?1, ?2, ?3, ?4)",
                params![ask.id, json(&ask.asks)?, now, json(&ask.out)?],
            )? > 0;
            if !is_new {
                return Ok(false);
            }
            let does: Vec<PressFor> = ask.answers.iter().map(|(_, does)| does.clone()).collect();
            let codes = offer_in(tx, &does, now)?;
            let say = Say {
                id: ask_id(&ask.id),
                parcel: Parcel::Message(ask.message(codes)),
                about: About {
                    to: ask.to.clone(),
                    turn_id: ask.turn_id.clone(),
                    request_id: Some(ask.id.clone()),
                },
            };
            add_out(tx, &say, now)
        })
    }

    /// All that was told and is not over.
    pub fn open_asks(&self) -> Result<Vec<Told>> {
        let db = self.db.lock();
        let mut query = db.prepare(
            "SELECT id, asks, told, over_at IS NOT NULL FROM asked
             WHERE over_at IS NULL ORDER BY at, id",
        )?;
        let rows = query.query_map([], read)?;
        rows.map(|row| told(row?)).collect()
    }

    /// What was told of `id`.
    pub fn told(&self, id: &str) -> Result<Option<Told>> {
        let db = self.db.lock();
        let sql = "SELECT id, asks, told, over_at IS NOT NULL FROM asked WHERE id = ?1";
        db.query_row(sql, [id], read)
            .optional()?
            .map(told)
            .transpose()
    }

    /// Since when the person can read what was told of `id`.
    pub fn arrived_at(&self, id: &str) -> Result<Option<i64>> {
        let db = self.db.lock();
        let sql = "SELECT MIN(at) FROM shown WHERE request_id = ?1";
        Ok(db.query_row(sql, [id], |row| row.get(0))?)
    }

    /// `id` waits no more, and each message that asked it becomes `last`. One
    /// that did not go out yet is not sent any more. Only the first time.
    pub fn ask_is_over(&self, id: &str, last: &Out, now: i64) -> Result<()> {
        self.in_one_step(|tx| {
            let is_first = tx.execute(
                "UPDATE asked SET told = ?2, over_at = ?3 WHERE id = ?1 AND over_at IS NULL",
                params![id, json(last)?, now],
            )? > 0;
            if !is_first {
                return Ok(());
            }
            tx.execute(
                "UPDATE outbox SET state = 'dropped', parcel = NULL
                 WHERE id = ?1 AND state = 'waits'",
                [ask_id(id)],
            )?;
            let messages: Vec<String> = {
                let mut query = tx.prepare("SELECT message FROM shown WHERE request_id = ?1")?;
                let rows = query.query_map([id], |row| row.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for message in messages {
                change(tx, &MessageRef(message), last, now)?;
            }
            Ok(())
        })
    }

    /// Somebody pressed a button of `message`, which asked `id`, and that is
    /// over. When the message could not be changed so far it is tried again,
    /// into `otherwise` when nobody knows any more what stood there.
    pub fn say_over_again(
        &self,
        id: &str,
        message: &MessageRef,
        otherwise: &Out,
        now: i64,
    ) -> Result<()> {
        self.in_one_step(|tx| match over(tx, id)? {
            Some(last) => change(tx, message, last.as_ref().unwrap_or(otherwise), now),
            None => Ok(()),
        })
    }
}

/// The message `message` arrived, which asks `id`. What is over by now is said
/// right away.
pub(super) fn arrived(
    tx: &Transaction<'_>,
    id: &str,
    message: &MessageRef,
    now: i64,
) -> Result<()> {
    match over(tx, id)?.flatten() {
        Some(last) => change(tx, message, &last, now),
        None => Ok(()),
    }
}

/// Takes out the words that nobody needs any more, and after `old` all of it.
pub(super) fn tidy(tx: &Transaction<'_>, a_day_ago: i64, old: i64) -> Result<()> {
    tx.execute(
        "UPDATE asked SET told = NULL WHERE over_at < ?1",
        [a_day_ago],
    )?;
    tx.execute("DELETE FROM asked WHERE over_at < ?1", [old])?;
    Ok(())
}

/// What the messages of `id` say in the end, when it is over.
fn over(tx: &Transaction<'_>, id: &str) -> Result<Option<Option<Out>>> {
    let sql = "SELECT told FROM asked WHERE id = ?1 AND over_at IS NOT NULL";
    let last: Option<Option<String>> = tx.query_row(sql, [id], |row| row.get(0)).optional()?;
    let read = |last: Option<String>| last.as_deref().map(from_json).transpose();
    last.map(read).transpose()
}

/// `message` is to become `last`: once, and again when that was given up. It
/// stays about what it was, so an answer to it still finds its way. But without
/// a name over it, it is for nobody any more: then it also goes out when what it
/// was for is a group that keeps to itself by now.
fn change(tx: &Transaction<'_>, message: &MessageRef, last: &Out, now: i64) -> Result<()> {
    let parcel = Parcel::Change(message.clone(), last.clone());
    let sql = "SELECT about FROM shown WHERE message = ?1";
    let about: Option<String> = tx
        .query_row(sql, [&message.0], |row| row.get(0))
        .optional()?;
    let about = match about {
        Some(about) if last.who.is_none() => json(&About {
            to: None,
            ..from_json(&about)?
        })?,
        Some(about) => about,
        None => json(&About::default())?,
    };
    tx.execute(
        "INSERT INTO outbox (id, kept_at, state, parcel, about) VALUES (?1, ?2, 'waits', ?3, ?4)
         ON CONFLICT (id) DO UPDATE
         SET state = 'waits', parcel = excluded.parcel, kept_at = excluded.kept_at,
             tries = 0, not_before = 0
         WHERE state = 'dropped'",
        params![format!("over:{}", message.0), now, json(&parcel)?, about],
    )?;
    Ok(())
}

fn ask_id(id: &str) -> String {
    format!("ask:{id}")
}

type Columns = (String, String, Option<String>, bool);

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Columns> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}

fn told((id, asks, out, is_over): Columns) -> Result<Told> {
    Ok(Told {
        id,
        asks: from_json(&asks)?,
        out: out.as_deref().map(from_json).transpose()?,
        is_over,
    })
}

#[cfg(test)]
#[path = "asks_tests.rs"]
mod tests;
