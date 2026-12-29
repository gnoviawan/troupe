//! What goes out, what each of our messages was about, and what its buttons do.

use std::path::PathBuf;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::super::{random_code, Mark, MessageRef, Out};
use super::{from_json, json, MessengerStore, Result, StoreError};

/// Something to bring to the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Parcel {
    Message(Out),
    /// What one of our messages is to become.
    Change(MessageRef, Out),
    /// A file on this computer, read when it is sent.
    #[serde(rename_all = "camelCase")]
    File {
        path: PathBuf,
        name: String,
        answers: Option<MessageRef>,
        silent: bool,
    },
}

/// What a message of ours is about, for when the person answers it or it has to
/// change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct About {
    /// Whom an answer to it is for, as in [`MessengerStore::assign`].
    pub to: Option<String>,
    pub turn_id: Option<String>,
    /// The request or the question it asks.
    pub request_id: Option<String>,
}

/// The next to go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outbound {
    pub id: String,
    pub kept_at: i64,
    pub parcel: Parcel,
    /// So often it was tried already.
    pub tries: u32,
    /// Not to be tried before.
    pub not_before: i64,
}

/// What a button does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PressFor {
    #[serde(rename_all = "camelCase")]
    Request {
        request_id: String,
        option_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Question { question_id: String, answer: String },
    /// The message `mark` is for `to`.
    #[serde(rename_all = "camelCase")]
    Whom { mark: Mark, to: String },
    #[serde(rename_all = "camelCase")]
    Stop { turn_id: String },
}

/// What a press means now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pressed {
    /// The first press on any button of that offer. It is taken from now on.
    Now(PressFor),
    /// Somebody pressed one of them before.
    Before,
    /// No button of ours, or one from more than 30 days ago.
    Unknown,
}

impl MessengerStore {
    /// Puts `parcel` behind those that wait. `id` says what caused it, such as
    /// `turn:<id>`: the same one is never sent twice, and then this is `false`.
    pub fn post(&self, id: &str, parcel: &Parcel, about: &About, now: i64) -> Result<bool> {
        let added = self.db.lock().execute(
            "INSERT OR IGNORE INTO outbox (id, kept_at, state, parcel, about)
             VALUES (?1, ?2, 'waits', ?3, ?4)",
            params![id, now, json(parcel)?, json(about)?],
        )?;
        Ok(added > 0)
    }

    /// The one that waited longest, also when its time has not come yet: those
    /// behind it wait too, so that all arrive in order.
    pub fn next_out(&self) -> Result<Option<Outbound>> {
        let db = self.db.lock();
        loop {
            let row = db
                .query_row(
                    "SELECT id, kept_at, parcel, tries, not_before FROM outbox
                     WHERE state = 'waits' ORDER BY seq LIMIT 1",
                    [],
                    |row| {
                        let parcel: Option<String> = row.get(2)?;
                        let id: String = row.get(0)?;
                        Ok((id, row.get(1)?, parcel, row.get(3)?, row.get(4)?))
                    },
                )
                .optional()?;
            let Some((id, kept_at, parcel, tries, not_before)) = row else {
                return Ok(None);
            };
            if let Ok(parcel) = from_json(&parcel.unwrap_or_default()) {
                return Ok(Some(Outbound {
                    id,
                    kept_at,
                    parcel,
                    tries,
                    not_before,
                }));
            }
            log::warn!("[crew-messenger] one that goes out cannot be read any more");
            drop_out(&db, &id)?;
        }
    }

    /// It arrived. With the message it became, it is known later what an answer
    /// to that one is about.
    pub fn sent(&self, id: &str, message: Option<&MessageRef>, now: i64) -> Result<()> {
        self.in_one_step(|tx| {
            tx.execute(
                "UPDATE outbox SET state = 'sent', parcel = NULL WHERE id = ?1",
                [id],
            )?;
            let Some(message) = message else {
                return Ok(());
            };
            let about: Option<String> = tx
                .query_row("SELECT about FROM outbox WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .optional()?;
            let Some(about) = about else {
                return Ok(());
            };
            let request_id = from_json::<About>(&about)?.request_id;
            tx.execute(
                "INSERT OR REPLACE INTO shown (message, at, about, request_id)
                 VALUES (?1, ?2, ?3, ?4)",
                params![message.0, now, about, request_id],
            )?;
            Ok(())
        })
    }

    /// It did not arrive, and is tried again at `not_before`.
    pub fn try_later(&self, id: &str, not_before: i64) -> Result<()> {
        self.db.lock().execute(
            "UPDATE outbox SET tries = tries + 1, not_before = ?2
             WHERE id = ?1 AND state = 'waits'",
            params![id, not_before],
        )?;
        Ok(())
    }

    /// It is not sent any more.
    pub fn not_sent(&self, id: &str) -> Result<()> {
        drop_out(&self.db.lock(), id)
    }

    /// What our message `message` was about, when it is known.
    pub fn about(&self, message: &MessageRef) -> Result<Option<About>> {
        let db = self.db.lock();
        let about: Option<String> = db
            .query_row(
                "SELECT about FROM shown WHERE message = ?1",
                [&message.0],
                |row| row.get(0),
            )
            .optional()?;
        about.as_deref().map(from_json).transpose()
    }

    /// Our messages that ask `request_id`, the oldest first.
    pub fn shown_for(&self, request_id: &str) -> Result<Vec<MessageRef>> {
        let db = self.db.lock();
        let mut query =
            db.prepare("SELECT message FROM shown WHERE request_id = ?1 ORDER BY seq")?;
        let all = query.query_map([request_id], |row| row.get(0).map(MessageRef))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// The codes for buttons of one message, in the order of `choices`. The
    /// first press on any of them is the only one that counts.
    pub fn offer(&self, choices: &[PressFor], now: i64) -> Result<Vec<String>> {
        let code = || random_code(16).ok_or(StoreError::NoRandom);
        let offer = code()?;
        self.in_one_step(|tx| {
            let mut codes = Vec::with_capacity(choices.len());
            for choice in choices {
                let code = code()?;
                tx.execute(
                    "INSERT INTO press (code, offer, at, what) VALUES (?1, ?2, ?3, ?4)",
                    params![code, offer, now, json(choice)?],
                )?;
                codes.push(code);
            }
            Ok(codes)
        })
    }

    /// Takes the press with `code`, and with it all buttons of its message.
    pub fn press(&self, code: &str) -> Result<Pressed> {
        self.in_one_step(|tx| {
            let found: Option<(String, String)> = tx
                .query_row(
                    "SELECT offer, what FROM press WHERE code = ?1",
                    [code],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((offer, what)) = found else {
                return Ok(Pressed::Unknown);
            };
            let taken = tx.execute(
                "UPDATE press SET taken = 1 WHERE offer = ?1 AND taken = 0",
                [offer],
            )?;
            if taken == 0 {
                return Ok(Pressed::Before);
            }
            Ok(Pressed::Now(from_json(&what)?))
        })
    }

    /// The press with `code` could not be done and may be pressed again, as may
    /// the other buttons of its message.
    pub fn press_again(&self, code: &str) -> Result<()> {
        self.db.lock().execute(
            "UPDATE press SET taken = 0
             WHERE offer = (SELECT offer FROM press WHERE code = ?1)",
            [code],
        )?;
        Ok(())
    }
}

fn drop_out(db: &Connection, id: &str) -> Result<()> {
    db.execute(
        "UPDATE outbox SET state = 'dropped', parcel = NULL WHERE id = ?1 AND state = 'waits'",
        [id],
    )?;
    Ok(())
}
