//! What came in, from the moment it was fetched to the end of its turn.
//!
//! | State | It |
//! |---|---|
//! | `new` | was kept, and nobody looked at it |
//! | `waits` | is a message, and it is known for whom |
//! | `begun` | is in a turn that may have started |
//! | `taken` | is in a turn that has it. The text is gone from here. |
//! | `done` | is over. Only its mark is left, so it is known when it comes again. |

use rusqlite::{params, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};

use super::super::letter::message;
use super::super::{Came, Mark, MessageRef, What, Written};
use super::outbox::{add_all, Say};
use super::{from_json, json, read_link, MessengerStore, Result, WAITS_FOR_MS};

/// So many messages wait at once.
const MAX_WAITING: i64 = 200;

/// Something that came in and is not over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inbound {
    pub mark: Mark,
    /// When it was written.
    pub at: i64,
    /// When this computer got it.
    pub kept_at: i64,
    pub what: What,
    /// Whom it is for, in the words of [`MessengerStore::assign`].
    pub to: Option<String>,
}

/// What [`MessengerStore::keep`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kept {
    /// So many are new.
    pub new: usize,
    /// So many messages were not kept, since enough wait already.
    pub too_many: usize,
}

/// A turn whose messages are not over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Begun {
    pub turn_id: String,
    pub to: String,
    /// In the order they came. Empty once the turn has them.
    pub messages: Vec<Inbound>,
}

impl MessengerStore {
    /// Keeps what a look for news brought, and up to where it read. Only after
    /// this may the messenger be asked for more. What is known already and what
    /// is not from the connected person is left out. A changed message takes the
    /// place of the first one while that one waits; when it is too late for
    /// that, since a turn has the first one, it is kept as [`What::Changed`]. A
    /// change after which it says the same is over at once.
    pub fn keep(&self, came: &[Came], up_to: Option<Mark>, now: i64) -> Result<Kept> {
        self.in_one_step(|tx| {
            let mut kept = Kept::default();
            let Some(link) = read_link(tx)? else {
                return Ok(kept);
            };
            let mut waiting: i64 = tx.query_row(
                "SELECT COUNT(*) FROM inbox WHERE message IS NOT NULL
                 AND state IN ('new', 'waits')",
                [],
                |row| row.get(0),
            )?;
            for one in came {
                let is_theirs = link
                    .person
                    .as_ref()
                    .is_some_and(|(person, talk)| person.id == one.from.id && *talk == one.talk);
                if !is_theirs {
                    continue;
                }
                let written = message(&one.what);
                let message = written.map(|written| &written.message.0);
                let print = written.map(print_of).transpose()?;
                // A change may only take the place of one that waits.
                let is_message = matches!(one.what, What::Message(_));
                let is_too_many = is_message && waiting >= MAX_WAITING;
                let is_same = match (&one.what, &print) {
                    (What::Changed(written), Some(print)) => says_the_same(tx, written, print)?,
                    _ => false,
                };
                let (state, what) = if is_too_many || is_same {
                    ("done", None)
                } else {
                    ("new", Some(json(&one.what)?))
                };
                let added = tx.execute(
                    "INSERT OR IGNORE INTO inbox (mark, at, kept_at, state, message, what, print)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![one.mark.0, one.at, now, state, message, what, print],
                )?;
                if added == 0 || is_same {
                    continue;
                }
                if is_too_many {
                    kept.too_many += 1;
                } else if is_changed_in_time(tx, one)? {
                    tx.execute(
                        "UPDATE inbox SET state = 'done', what = NULL WHERE mark = ?1",
                        [one.mark.0],
                    )?;
                } else {
                    kept.new += 1;
                    waiting += i64::from(message.is_some());
                }
            }
            if let Some(Mark(up_to)) = up_to {
                tx.execute(
                    "UPDATE link SET after = ?1, news_at = ?2",
                    params![up_to, now],
                )?;
            }
            Ok(kept)
        })
    }

    /// What nobody looked at yet, in the order it came.
    pub fn new_ones(&self) -> Result<Vec<Inbound>> {
        self.read_inbox("state = 'new'", &[])
    }

    /// The messages that wait for a turn with `to`, in the order they came.
    pub fn waiting_for(&self, to: &str) -> Result<Vec<Inbound>> {
        self.read_inbox("state = 'waits' AND goes_to = ?1", &[&to])
    }

    /// Everybody for whom a message waits, who waited longest first.
    pub fn awaited(&self) -> Result<Vec<String>> {
        let db = self.db.lock();
        let mut query = db.prepare(
            "SELECT goes_to FROM inbox WHERE state = 'waits' GROUP BY goes_to ORDER BY MIN(seq)",
        )?;
        let all = query.query_map([], |row| row.get(0))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// It is known for whom the new one `mark` is. What stands in `to` is the
    /// caller's business. `false` when it is no new one any more.
    pub fn assign(&self, mark: Mark, to: &str) -> Result<bool> {
        let changed = self.db.lock().execute(
            "UPDATE inbox SET state = 'waits', goes_to = ?2 WHERE mark = ?1 AND state = 'new'",
            params![mark.0, to],
        )?;
        Ok(changed > 0)
    }

    /// `mark` needs nothing more: a press or a command that was done, or a
    /// message that gets no turn. `false` when it is in a turn, or was over.
    pub fn finish(&self, mark: Mark) -> Result<bool> {
        let changed = self.db.lock().execute(
            "UPDATE inbox SET state = 'done', what = NULL
             WHERE mark = ?1 AND state IN ('new', 'waits')",
            [mark.0],
        )?;
        Ok(changed > 0)
    }

    /// Puts the waiting messages `marks` into the turn `turn_id`, all or none.
    /// Do this before the turn starts: after a restart [`Self::begun`] has the
    /// same messages under the same id, and a turn's id starts one only once.
    pub fn begin(&self, marks: &[Mark], turn_id: &str) -> Result<bool> {
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for mark in marks {
            let changed = tx.execute(
                "UPDATE inbox SET state = 'begun', turn_id = ?2
                 WHERE mark = ?1 AND state = 'waits'",
                params![mark.0, turn_id],
            )?;
            if changed == 0 {
                // Dropped without a commit, which undoes the others.
                return Ok(false);
            }
        }
        tx.commit()?;
        Ok(!marks.is_empty())
    }

    /// The turn has its messages, and keeps them itself.
    pub fn taken(&self, turn_id: &str) -> Result<()> {
        self.db.lock().execute(
            "UPDATE inbox SET state = 'taken', what = NULL WHERE turn_id = ?1 AND state = 'begun'",
            [turn_id],
        )?;
        Ok(())
    }

    /// The turn could not start yet: its messages wait again, before those that
    /// came later. Nothing for one that has them already.
    pub fn wait_again(&self, turn_id: &str) -> Result<()> {
        self.db.lock().execute(
            "UPDATE inbox SET state = 'waits', turn_id = NULL
             WHERE turn_id = ?1 AND state = 'begun'",
            [turn_id],
        )?;
        Ok(())
    }

    /// Whether the turn still is to have its messages. Not any more when the
    /// connection was ended meanwhile.
    pub fn is_to_start(&self, turn_id: &str) -> Result<bool> {
        Ok(self.db.lock().query_row(
            "SELECT EXISTS (SELECT 1 FROM inbox WHERE turn_id = ?1 AND state = 'begun')",
            [turn_id],
            |row| row.get(0),
        )?)
    }

    /// The turn ended, or could not start and never will, and the person is told
    /// `says` of it. `true` only the first time, and only then it is said.
    pub fn turn_over(&self, turn_id: &str, says: &[Say], now: i64) -> Result<bool> {
        let is_first = self.in_one_step(|tx| {
            let changed = tx.execute(
                "UPDATE inbox SET state = 'done', what = NULL
                 WHERE turn_id = ?1 AND state IN ('begun', 'taken')",
                [turn_id],
            )?;
            if changed > 0 {
                add_all(tx, says, now)?;
            }
            Ok(changed > 0)
        })?;
        self.goes_out.notify_one();
        Ok(is_first)
    }

    /// [`Self::finish`] for all of `marks`, and the person is told `say` when one
    /// of them was not over yet.
    pub fn finish_with(&self, marks: &[Mark], say: Option<&Say>, now: i64) -> Result<bool> {
        let is_first = self.in_one_step(|tx| {
            let mut changed = 0;
            for mark in marks {
                changed += tx.execute(
                    "UPDATE inbox SET state = 'done', what = NULL
                     WHERE mark = ?1 AND state IN ('new', 'waits')",
                    [mark.0],
                )?;
            }
            if let Some(say) = say.filter(|_| changed > 0) {
                add_all(tx, std::slice::from_ref(say), now)?;
            }
            Ok(changed > 0)
        })?;
        self.goes_out.notify_one();
        Ok(is_first)
    }

    /// The message `mark` answered a question, so the one who asked has it.
    pub fn was_answer(&self, mark: Mark) -> Result<()> {
        self.db.lock().execute(
            "UPDATE inbox SET state = 'done', what = NULL, is_answer = 1
             WHERE mark = ?1 AND state IN ('new', 'waits')",
            [mark.0],
        )?;
        Ok(())
    }

    /// Whom the person's own `message` was for, and whether they have it: in a
    /// turn, or as an answer. `None` when that is not known, or it was for
    /// nobody.
    pub fn went_to(&self, message: &MessageRef) -> Result<Option<(String, bool)>> {
        let db = self.db.lock();
        let to = db.query_row(
            "SELECT goes_to, turn_id IS NOT NULL OR is_answer FROM inbox
             WHERE message = ?1 AND goes_to IS NOT NULL
             ORDER BY turn_id IS NULL AND NOT is_answer, seq DESC LIMIT 1",
            [&message.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        );
        Ok(to.optional()?)
    }

    /// For whom the turn `turn_id` was, and the last message of the person in it,
    /// which its answer goes under. `None` when the connection was ended since.
    pub fn asked_in(&self, turn_id: &str) -> Result<Option<(String, Option<MessageRef>)>> {
        let db = self.db.lock();
        let asked = db.query_row(
            "SELECT goes_to, message FROM inbox WHERE turn_id = ?1 AND goes_to IS NOT NULL
             ORDER BY message IS NULL, seq DESC LIMIT 1",
            [turn_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get::<_, Option<String>>(1)?.map(MessageRef),
                ))
            },
        );
        Ok(asked.optional()?)
    }

    /// The turns in groups that are over here, of messages that came after
    /// `since`, the oldest first. More may be said there for them.
    pub fn in_groups_since(&self, since: i64) -> Result<Vec<(String, String)>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT turn_id, goes_to FROM inbox
             WHERE turn_id IS NOT NULL AND state = 'done' AND kept_at > ?1
             AND substr(goes_to, 1, 1) = '#'
             GROUP BY turn_id ORDER BY MIN(seq)",
        )?;
        let all = query.query_map([since], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// The turns that are not over, the oldest first. After a restart: one with
    /// messages may not have started, one without had them and was cut off.
    pub fn begun(&self) -> Result<Vec<Begun>> {
        let turns: Vec<(String, Option<String>)> = {
            let db = self.db.lock();
            let mut query = db.prepare(
                "SELECT turn_id, goes_to FROM inbox WHERE state IN ('begun', 'taken')
                 GROUP BY turn_id ORDER BY MIN(seq)",
            )?;
            let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut begun = Vec::with_capacity(turns.len());
        for (turn_id, to) in turns {
            begun.push(Begun {
                messages: self.read_inbox("state = 'begun' AND turn_id = ?1", &[&turn_id])?,
                turn_id,
                to: to.unwrap_or_default(),
            });
        }
        Ok(begun)
    }

    /// What came in more than a day ago and got no turn. The caller ends it and
    /// tells the person.
    pub fn given_up(&self, now: i64) -> Result<Vec<Inbound>> {
        self.read_inbox(
            "state IN ('new', 'waits') AND kept_at < ?1",
            &[&(now - WAITS_FOR_MS)],
        )
    }

    /// One that cannot be read is left out: it must not stop the others.
    fn read_inbox(&self, when: &str, values: &[&dyn rusqlite::ToSql]) -> Result<Vec<Inbound>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(&format!(
            "SELECT mark, at, kept_at, what, goes_to FROM inbox
             WHERE {when} AND what IS NOT NULL ORDER BY seq"
        ))?;
        let mut rows = query.query(values)?;
        let mut all = Vec::new();
        while let Some(row) = rows.next()? {
            let Ok(what) = from_json(&row.get::<_, String>(3)?) else {
                log::warn!("[crew-messenger] one that came in cannot be read any more");
                continue;
            };
            all.push(Inbound {
                mark: Mark(row.get(0)?),
                at: row.get(1)?,
                kept_at: row.get(2)?,
                what,
                to: row.get(4)?,
            });
        }
        Ok(all)
    }
}

/// What `written` says, as a number that nobody reads anything from. Not under
/// which number the messenger has its files: that may be another one each time.
fn print_of(written: &Written) -> Result<String> {
    let files = written.files.iter();
    let files: Vec<_> = files
        .map(|file| (&file.name, &file.claimed_type, file.bytes))
        .collect();
    let says = json(&(
        &written.message,
        &written.text,
        &written.forwarded,
        &written.quoted,
        files,
        written.unreadable,
    ))?;
    Ok(format!("{:x}", Sha256::digest(says)))
}

/// Whether the newest version of the message in `written` has the same `print`.
/// The messenger also tells of a change when only a mark was put on it.
fn says_the_same(tx: &Transaction<'_>, written: &Written, print: &str) -> Result<bool> {
    let newest: Option<Option<String>> = tx
        .query_row(
            "SELECT print FROM inbox WHERE message = ?1 ORDER BY seq DESC LIMIT 1",
            [&written.message.0],
            |row| row.get(0),
        )
        .optional()?;
    Ok(newest.flatten().as_deref() == Some(print))
}

/// Whether `one` changes a message that still waits. That one is changed then.
fn is_changed_in_time(tx: &Transaction<'_>, one: &Came) -> Result<bool> {
    let What::Changed(written) = &one.what else {
        return Ok(false);
    };
    let changed = tx.execute(
        "UPDATE inbox SET what = ?2
         WHERE message = ?1 AND state IN ('new', 'waits') AND mark <> ?3",
        params![
            written.message.0,
            json(&What::Message(written.clone()))?,
            one.mark.0
        ],
    )?;
    Ok(changed > 0)
}
