//! What the crew asked the person, from the message that tells it to what that
//! message says in the end.
//!
//! It is told once, together with what its buttons do. Once it is over, every
//! message that asked it says so, also one that was on its way meanwhile: which
//! these are is looked up when the change goes out, behind them.

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::super::{Button, Does, MessageRef, Out};
use super::outbox::{add_all, drop_out, offer_in};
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
        let is_new = self.in_one_step(|tx| {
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
                    ..About::default()
                },
            };
            add_all(tx, &[say], now)
        })?;
        self.goes_out.notify_one();
        Ok(is_new)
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
            drop_out(tx, &ask_id(id))?;
            let change = Parcel::ChangeAbout(id.to_string(), last.clone());
            change_to(tx, format!("over:{id}"), change, now)
        })?;
        self.goes_out.notify_one();
        Ok(())
    }

    /// Somebody pressed a button of `message`, which asked `id`, and that is
    /// over. So the message still has its buttons: the change of all may have
    /// been given up, or nobody noted that this one arrived. It becomes what
    /// they became, or `otherwise` when nobody knows that any more.
    pub fn say_over_again(
        &self,
        id: &str,
        message: &MessageRef,
        otherwise: &Out,
        now: i64,
    ) -> Result<()> {
        self.in_one_step(|tx| {
            let sql = "SELECT told FROM asked WHERE id = ?1 AND over_at IS NOT NULL";
            let last: Option<Option<String>> =
                tx.query_row(sql, [id], |row| row.get(0)).optional()?;
            let last = match last {
                Some(Some(last)) => from_json(&last)?,
                Some(None) => otherwise.clone(),
                None => return Ok(()),
            };
            let change = Parcel::Change(message.clone(), last);
            change_to(tx, format!("over:{id}:{}", message.0), change, now)
        })?;
        self.goes_out.notify_one();
        Ok(())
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

/// Sends `change` as `id`: once, and again when that was given up. It is about
/// nobody, so it also goes when a group keeps to itself by now: what stands on
/// the phone of that has to go. What an answer to the message is for stays as it
/// was.
fn change_to(tx: &Transaction<'_>, id: String, change: Parcel, now: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM outbox WHERE id = ?1 AND state = 'dropped'",
        [&id],
    )?;
    let say = Say {
        id,
        parcel: change,
        about: About::default(),
    };
    add_all(tx, &[say], now).map(drop)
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
