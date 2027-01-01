//! What this computer keeps of the messenger, in `crew-messenger.sqlite`: who
//! is connected, what came in and waits for its turn, what goes out, which of
//! our messages was about what, and what each button does.
//!
//! Its promise is that nothing happens twice. What came in is known by its
//! [`Mark`], what goes out by what caused it, a press by its code: each call
//! that does something for the first time says so, and only once, also after
//! this computer went off in between.
//!
//! Texts are here only as long as somebody needs them. The key never is. A
//! file from a newer Troupe is left as it is ([`StoreError::Newer`]).

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use super::{Address, Contact, Kind, Mark, Person};
use crate::web::host_secrets;

mod asks;
pub use asks::{Ask, Asks, Told};
mod inbox;
pub use inbox::{Inbound, Kept};
mod outbox;
pub use outbox::{
    About, Happened, Happening, Outbound, Parcel, PressFor, Pressed, ReadUpTo, Say, CODE_LENGTH,
};

pub const DB_FILE_NAME: &str = "crew-messenger.sqlite";

/// Each entry upgrades `user_version` N to N+1. Append only. What is kept as
/// JSON needs one too when an older Troupe could not read it any more.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE link (
    id INTEGER PRIMARY KEY CHECK (id = 0),
    kind TEXT NOT NULL,
    contact TEXT NOT NULL,
    person TEXT,
    talk TEXT,
    state TEXT NOT NULL,
    after INTEGER,
    tells INTEGER NOT NULL DEFAULT 1,
    last_to TEXT,
    last_to_at INTEGER,
    heard_at INTEGER,
    since INTEGER NOT NULL
);
CREATE TABLE inbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    mark INTEGER NOT NULL UNIQUE,
    at INTEGER NOT NULL,
    kept_at INTEGER NOT NULL,
    state TEXT NOT NULL,
    message TEXT,
    what TEXT,
    goes_to TEXT,
    turn_id TEXT
);
CREATE INDEX idx_inbox_state ON inbox(state, seq);
CREATE INDEX idx_inbox_turn ON inbox(turn_id) WHERE turn_id IS NOT NULL;
CREATE TABLE outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    kept_at INTEGER NOT NULL,
    state TEXT NOT NULL,
    parcel TEXT,
    about TEXT NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    not_before INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_outbox_state ON outbox(state, seq);
CREATE TABLE shown (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    message TEXT NOT NULL UNIQUE,
    at INTEGER NOT NULL,
    about TEXT NOT NULL,
    request_id TEXT
);
CREATE INDEX idx_shown_request ON shown(request_id) WHERE request_id IS NOT NULL;
CREATE TABLE press (
    code TEXT PRIMARY KEY,
    offer TEXT NOT NULL,
    at INTEGER NOT NULL,
    what TEXT NOT NULL,
    taken INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_press_offer ON press(offer);
"#,
    r#"
CREATE TABLE asked (
    id TEXT PRIMARY KEY,
    asks TEXT NOT NULL,
    at INTEGER NOT NULL,
    told TEXT,
    over_at INTEGER
);
"#,
    r#"
CREATE TABLE pushed (
    id TEXT PRIMARY KEY,
    at INTEGER NOT NULL
);
"#,
    r#"
ALTER TABLE link ADD COLUMN news_at INTEGER;
ALTER TABLE inbox ADD COLUMN is_answer INTEGER NOT NULL DEFAULT 0;
ALTER TABLE inbox ADD COLUMN print TEXT;
"#,
];

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// How long it is known what came in, what went out and what a button does.
const KNOWN_FOR_MS: i64 = 30 * DAY_MS;
/// How long something waits to go out, or for its turn, before it is given up.
pub const WAITS_FOR_MS: i64 = DAY_MS;
/// After a week without anything new the messenger may give the next thing any
/// number, also a lower one.
const NUMBERS_LAST_FOR_MS: i64 = 6 * DAY_MS;
/// So many of our messages are known, the newest.
const MAX_SHOWN: i64 = 5000;

/// Why something could not be read or kept. Never holds what it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    /// The file is from a newer Troupe. It was not touched.
    Newer,
    /// Something in it is in no form this Troupe knows.
    Unreadable,
    /// SQLite's own number for it, when there is one.
    Database(Option<i32>),
    File(std::io::ErrorKind),
    /// This computer gives no random numbers.
    NoRandom,
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(error, _) => Self::Database(Some(error.extended_code)),
            _ => Self::Database(None),
        }
    }
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        Self::File(error.kind())
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// How the connection with the person stands. That there is no line right now
/// is not kept: it is found out anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkState {
    /// The key is good, and nobody said hello yet.
    Hello,
    On,
    KeyRefused,
    ReadElsewhere,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub kind: Kind,
    pub contact: Contact,
    /// The one person who may write, and their talk.
    pub person: Option<(Person, Address)>,
    pub state: LinkState,
    /// Up to where all that came in was read. See [`Self::looks_after`].
    pub after: Option<Mark>,
    /// When something came in last, from anybody.
    pub news_at: Option<i64>,
    /// Whether the person wants to be told what they did not ask for there.
    pub tells: bool,
    /// Whom the person wrote to last, and when.
    pub last_to: Option<(String, i64)>,
    /// When the messenger last answered.
    pub heard_at: Option<i64>,
    pub since: i64,
}

impl Link {
    /// What the next [`super::Courier::receive`] is given. After a quiet week
    /// nothing: the messenger would hold back what has a lower number. What it
    /// gives a second time then is known by its number. It is also nothing when
    /// the clock was set, for then nobody knows how long it was quiet.
    pub fn looks_after(&self, now: i64) -> Option<Mark> {
        let is_soon = |at: i64| (0..NUMBERS_LAST_FOR_MS).contains(&(now - at));
        self.after.filter(|_| self.news_at.is_some_and(is_soon))
    }
}

pub struct MessengerStore {
    db: Mutex<Connection>,
    /// See [`Self::has_something`].
    goes_out: Notify,
}

impl MessengerStore {
    /// Whether there is one in `data_dir`. In doubt there is: then opening it
    /// says what is wrong.
    pub fn is_in(data_dir: &Path) -> bool {
        data_dir.join(DB_FILE_NAME).try_exists().unwrap_or(true)
    }

    /// Opens the store in `data_dir`, or makes it, for this user alone. The
    /// file routes never serve it.
    pub fn open(data_dir: &Path) -> Result<Self> {
        let path = data_dir.join(DB_FILE_NAME);
        for ending in ["", "-wal", "-shm"] {
            host_secrets::protect(&PathBuf::from(format!("{}{ending}", path.display())));
        }
        // SQLite gives the files beside it the rights of this one.
        make_private(&path)?;
        let mut db = Connection::open(&path)?;
        let version: usize = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > MIGRATIONS.len() {
            log::warn!("[crew-messenger] the store is from a newer version: schema {version}");
            return Err(StoreError::Newer);
        }
        db.pragma_update(None, "journal_mode", "WAL")?;
        // What is taken out is overwritten, not only forgotten.
        db.pragma_update(None, "secure_delete", "ON")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        for (at, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = db.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", at + 1)?;
            tx.commit()?;
        }
        log::info!("[crew-messenger] store opened");
        Ok(Self {
            db: Mutex::new(db),
            goes_out: Notify::new(),
        })
    }

    /// The connection, or `None` when there is none.
    pub fn link(&self) -> Result<Option<Link>> {
        read_link(&self.db.lock())
    }

    /// Keeps `contact` as the one there is. Of another one from before all is
    /// taken out. The same one with a new key goes on where it was: with its
    /// person, and with what waits.
    pub fn connect(&self, kind: Kind, contact: &Contact, now: i64) -> Result<Link> {
        self.in_one_step(|tx| {
            let known = read_link(tx)?.filter(|link| link.contact.id == contact.id);
            let state = match &known {
                Some(link) if link.person.is_some() => LinkState::On,
                _ => LinkState::Hello,
            };
            if known.is_some() {
                tx.execute(
                    "UPDATE link SET contact = ?1, state = ?2",
                    params![json(contact)?, json(&state)?],
                )?;
            } else {
                clear(tx)?;
                tx.execute(
                    "INSERT INTO link (id, kind, contact, state, since)
                     VALUES (0, ?1, ?2, ?3, ?4)",
                    params![json(&kind)?, json(contact)?, json(&state)?, now],
                )?;
            }
            read_link(tx)?.ok_or(StoreError::Unreadable)
        })
    }

    /// Makes `person` the one who may write. `false` when somebody is that
    /// already, or no contact waits for a hello: the first one wins.
    pub fn meet(&self, person: &Person, talk: &Address, now: i64) -> Result<bool> {
        let changed = self.db.lock().execute(
            "UPDATE link SET person = ?1, talk = ?2, state = ?3, since = ?4
             WHERE person IS NULL",
            params![json(person)?, talk.0, json(&LinkState::On)?, now],
        )?;
        self.goes_out.notify_one();
        Ok(changed > 0)
    }

    /// Whether that is something new.
    pub fn set_state(&self, state: LinkState) -> Result<bool> {
        let changed = self.db.lock().execute(
            "UPDATE link SET state = ?1 WHERE state <> ?1",
            [json(&state)?],
        )?;
        self.goes_out.notify_one();
        Ok(changed > 0)
    }

    /// See [`Link::tells`].
    pub fn set_tells(&self, tells: bool) -> Result<()> {
        self.db
            .lock()
            .execute("UPDATE link SET tells = ?1", [tells])?;
        Ok(())
    }

    /// Remembers to whom the person wrote at `at`, unless they wrote to somebody
    /// after that. No screen shows it.
    pub fn wrote_to(&self, to: &str, at: i64) -> Result<()> {
        let set = "UPDATE link SET last_to = ?1, last_to_at = ?2
                   WHERE last_to_at IS NULL OR last_to_at <= ?2";
        self.db.lock().execute(set, params![to, at])?;
        Ok(())
    }

    /// The messenger answered at `now`. No screen shows it.
    pub fn heard(&self, now: i64) -> Result<()> {
        self.db
            .lock()
            .execute("UPDATE link SET heard_at = ?1", [now])?;
        Ok(())
    }

    /// Takes out the connection and all that was kept with it.
    pub fn disconnect(&self) -> Result<()> {
        self.in_one_step(clear)
    }

    /// Takes out what is not needed any more: what waited to go out for a day,
    /// and after 30 days what came in, what went out and what buttons do. What
    /// waits for its turn stays until [`Self::given_up`].
    pub fn tidy(&self, now: i64) -> Result<()> {
        self.in_one_step(|tx| {
            let old = now - KNOWN_FOR_MS;
            tx.execute(
                "DELETE FROM inbox WHERE state = 'done' AND kept_at < ?1",
                [old],
            )?;
            tx.execute(
                "UPDATE outbox SET state = 'dropped', parcel = NULL
                 WHERE state = 'waits' AND kept_at < ?1",
                [now - WAITS_FOR_MS],
            )?;
            tx.execute(
                "DELETE FROM outbox WHERE state <> 'waits' AND kept_at < ?1",
                [old],
            )?;
            tx.execute("DELETE FROM press WHERE at < ?1", [old])?;
            tx.execute("DELETE FROM pushed WHERE at < ?1", [now - WAITS_FOR_MS])?;
            tx.execute(
                "DELETE FROM shown WHERE at < ?1 OR seq <= (SELECT MAX(seq) FROM shown) - ?2",
                [old, MAX_SHOWN],
            )?;
            asks::tidy(tx, now - DAY_MS, old)
        })
    }

    /// All of `change`, or nothing when it fails.
    fn in_one_step<T>(&self, change: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        let done = change(&tx)?;
        tx.commit()?;
        Ok(done)
    }
}

/// Makes `path` if it is not there, and a file that only its user reads.
fn make_private(path: &Path) -> Result<()> {
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    #[cfg(unix)]
    file.set_permissions(
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600),
    )?;
    drop(file);
    Ok(())
}

fn clear(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "DELETE FROM link; DELETE FROM inbox; DELETE FROM outbox; DELETE FROM shown;
         DELETE FROM press; DELETE FROM asked; DELETE FROM pushed;",
    )?;
    Ok(())
}

fn read_link(db: &Connection) -> Result<Option<Link>> {
    db.query_row("SELECT * FROM link", [], |row| Ok(link_of(row)))
        .optional()?
        .transpose()
}

fn link_of(row: &Row<'_>) -> Result<Link> {
    let person: Option<String> = row.get("person")?;
    let person: Option<Person> = person.as_deref().map(from_json).transpose()?;
    let talk: Option<String> = row.get("talk")?;
    let after: Option<i64> = row.get("after")?;
    let last_to: Option<String> = row.get("last_to")?;
    let last_to_at: Option<i64> = row.get("last_to_at")?;
    Ok(Link {
        kind: from_json(&row.get::<_, String>("kind")?)?,
        contact: from_json(&row.get::<_, String>("contact")?)?,
        person: person.zip(talk.map(Address)),
        state: from_json(&row.get::<_, String>("state")?)?,
        after: after.map(Mark),
        news_at: row.get("news_at")?,
        tells: row.get("tells")?,
        last_to: last_to.zip(last_to_at),
        heard_at: row.get("heard_at")?,
        since: row.get("since")?,
    })
}

fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| StoreError::Unreadable)
}

/// The error of the parser may quote what it read, so only its kind is told.
fn from_json<T: DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|_| StoreError::Unreadable)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
