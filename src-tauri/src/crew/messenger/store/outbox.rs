//! What goes out, what each of our messages was about, and what its buttons do.

use std::path::PathBuf;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::super::{random_code, Mark, MessageRef, Out, Quiet};
use super::{from_json, json, MessengerStore, Result, StoreError};
use crate::crew::made::ByMark;

/// Something to bring to the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Parcel {
    Message(Out),
    /// What one of our messages is to become.
    Change(MessageRef, Out),
    /// What all our messages with this [`About::request_id`] are to become. They
    /// are looked up when this goes out, so one that still waited is there then.
    ChangeAbout(String, Out),
    /// A file on this computer, read when it is sent.
    #[serde(rename_all = "camelCase")]
    File {
        path: PathBuf,
        name: String,
        answers: Option<MessageRef>,
        silent: bool,
    },
    /// A file that a turn made, as it was then.
    #[serde(rename_all = "camelCase")]
    Made {
        file: ByMark,
        name: String,
        answers: Option<MessageRef>,
        silent: bool,
    },
    /// Words that are too long for a message, as a file.
    #[serde(rename_all = "camelCase")]
    Text {
        name: String,
        text: Quiet,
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
    /// The request or the question it asks. For a line of ours that changes
    /// later, the id it was posted under.
    pub request_id: Option<String>,
    /// What the person has read once it arrived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<ReadUpTo>,
}

/// How far a chat or a group is read. Only what is known on this computer: the
/// marks go to [`crate::web::chat_reads`] and to the group's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadUpTo {
    #[serde(rename_all = "camelCase")]
    Chat {
        chat: String,
        log_epoch: String,
        seq: u64,
    },
    #[serde(rename_all = "camelCase")]
    Group { group: String, rev: i64 },
}

/// What the person is told together with a change of what came in. See
/// [`MessengerStore::post`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Say {
    pub id: String,
    pub parcel: Parcel,
    pub about: About,
}

/// The next to go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outbound {
    pub id: String,
    pub kept_at: i64,
    pub parcel: Parcel,
    pub about: About,
    /// So often it was tried already.
    pub tries: u32,
    /// Not to be tried before.
    pub not_before: i64,
}

/// Of the code of a button.
pub const CODE_LENGTH: usize = 16;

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
        let (parcel, about) = (parcel.clone(), about.clone());
        let say = Say {
            id: id.to_string(),
            parcel,
            about,
        };
        self.post_all(std::slice::from_ref(&say), now)
    }

    /// [`Self::post`] for all of `says`, in this order and in one step. Whether
    /// any of them was new.
    pub fn post_all(&self, says: &[Say], now: i64) -> Result<bool> {
        let added = self.in_one_step(|tx| add_all(tx, says, now))?;
        self.goes_out.notify_one();
        Ok(added)
    }

    /// Ends when something may have to go out: it was posted, or the connection
    /// works again.
    pub async fn has_something(&self) {
        self.goes_out.notified().await;
    }

    /// Whether something was posted as `id`, sent or not.
    pub fn was_posted(&self, id: &str) -> Result<bool> {
        Ok(self.db.lock().query_row(
            "SELECT EXISTS (SELECT 1 FROM outbox WHERE id = ?1)",
            [id],
            |row| row.get(0),
        )?)
    }

    /// Who wrote after `since`, each once, as in [`About::to`].
    pub fn wrote_since(&self, since: i64) -> Result<Vec<String>> {
        let abouts: Vec<String> = {
            let db = self.db.lock();
            let mut query = db.prepare("SELECT about FROM shown WHERE at > ?1 ORDER BY seq")?;
            let rows = query.query_map([since], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut all = Vec::new();
        for about in abouts {
            if let Some(to) = from_json::<About>(&about)?
                .to
                .filter(|to| !all.contains(to))
            {
                all.push(to);
            }
        }
        Ok(all)
    }

    /// The one that waited longest, also when its time has not come yet: those
    /// behind it wait too, so that all arrive in order. Only the news that this
    /// computer was off, `off:<since>`, goes before the others.
    pub fn next_out(&self) -> Result<Option<Outbound>> {
        let db = self.db.lock();
        loop {
            let row = db
                .query_row(
                    "SELECT id, kept_at, parcel, about, tries, not_before FROM outbox
                     WHERE state = 'waits'
                     ORDER BY id NOT LIKE 'off:%', seq LIMIT 1",
                    [],
                    |row| {
                        let parcel: Option<String> = row.get(2)?;
                        let about: String = row.get(3)?;
                        let id: String = row.get(0)?;
                        let content = (parcel.unwrap_or_default(), about);
                        Ok((id, row.get(1)?, content, row.get(4)?, row.get(5)?))
                    },
                )
                .optional()?;
            let Some((id, kept_at, (parcel, about), tries, not_before)) = row else {
                return Ok(None);
            };
            if let (Ok(parcel), Ok(about)) = (from_json(&parcel), from_json(&about)) {
                return Ok(Some(Outbound {
                    id,
                    kept_at,
                    parcel,
                    about,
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
            message.map_or(Ok(()), |message| show(tx, id, message, now))
        })
    }

    /// The first part of it arrived, as `message`. `rest` takes its place in the
    /// line, before all that waits behind it.
    pub fn goes_on(&self, id: &str, message: &MessageRef, rest: &Parcel, now: i64) -> Result<()> {
        self.in_one_step(|tx| {
            tx.execute(
                "UPDATE outbox SET parcel = ?2, tries = 0, not_before = 0
                 WHERE id = ?1 AND state = 'waits'",
                params![id, json(rest)?],
            )?;
            show(tx, id, message, now)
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
        self.in_one_step(|tx| offer_in(tx, choices, now))
    }

    /// What the button with `code` does, whether it was pressed or not.
    pub fn button(&self, code: &str) -> Result<Option<PressFor>> {
        let db = self.db.lock();
        let what: Option<String> = db
            .query_row("SELECT what FROM press WHERE code = ?1", [code], |row| {
                row.get(0)
            })
            .optional()?;
        what.as_deref().map(from_json).transpose()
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

/// See [`MessengerStore::offer`].
pub(super) fn offer_in(tx: &Connection, choices: &[PressFor], now: i64) -> Result<Vec<String>> {
    let code = || random_code(CODE_LENGTH).ok_or(StoreError::NoRandom);
    let offer = code()?;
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
}

/// Puts each of `says` behind what waits, once.
pub(super) fn add_all(db: &Connection, says: &[Say], now: i64) -> Result<bool> {
    let mut added = 0;
    for say in says {
        added += db.execute(
            "INSERT OR IGNORE INTO outbox (id, kept_at, state, parcel, about)
             VALUES (?1, ?2, 'waits', ?3, ?4)",
            params![say.id, now, json(&say.parcel)?, json(&say.about)?],
        )?;
    }
    Ok(added > 0)
}

/// What was posted as `id` is there as `message`, and it is known later what an
/// answer to that is about.
fn show(tx: &Transaction<'_>, id: &str, message: &MessageRef, now: i64) -> Result<()> {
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
}

pub(super) fn drop_out(db: &Connection, id: &str) -> Result<()> {
    db.execute(
        "UPDATE outbox SET state = 'dropped', parcel = NULL WHERE id = ?1 AND state = 'waits'",
        [id],
    )?;
    Ok(())
}
