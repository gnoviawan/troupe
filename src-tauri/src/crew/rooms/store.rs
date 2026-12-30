//! The transcripts of every group, in `crew-rooms.sqlite` next to the crew
//! record: messages and turns in one table, and the queue of turns that have
//! not started.
//!
//! Each change of a turn's state names the state it starts from, so two
//! callers that race end it once. `rev` comes from one counter for the whole
//! store: a higher one is a later change, of any row.
//!
//! A message and a retry keep the id of the command that made them. The
//! command ledger forgets it when the host restarts; a client that sends the
//! command again then gets what is stored here, not a second copy.

use std::collections::HashSet;
use std::path::Path;

use parking_lot::Mutex;
use rusqlite::types::{Type, ValueRef};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde::de::DeserializeOwned;
use serde_json::Value;
use troupe_crew_words::talks::Talk;

mod context;
pub use context::{Asked, Missed, Read};
mod elsewhere;
pub use elsewhere::{AskedBy, Did, Elsewhere, MAX_QUOTED};
mod files;
pub use files::{FileCopy, GroupFile, Waits};
mod from_phone;
mod groups;
mod hand_offs;
pub use hand_offs::Ask;
use hand_offs::UNREPORTED;
mod late;
pub use late::Late;
mod look_back;
pub use look_back::{By, Look, Piece, PieceId};
mod outside;
mod ran_on;
use ran_on::json;
mod read_mark;
mod runs;
pub use read_mark::ReadMark;
pub use runs::{command_of_run, STILL_WORKING};
mod take_back;
mod topic;
pub use take_back::TakeBack;
mod unseen;
pub use unseen::{Seen, Told, Written};
mod waits;
mod works;
pub use works::Works;

use super::files::{RoomFile, RoomFiles};
use super::model::{
    chat_turn_id, ByRoutine, Cause, End, Entry, Message, NewTurn, Target, Turn, TurnState, Via,
    Wait, MAX_REPLY_BYTES,
};
use crate::acp::provider_errors::WENT_IN_CIRCLES;
use crate::automation::model::wire_name;
use crate::crew::rooms::works::Work;

pub const DB_FILE_NAME: &str = "crew-rooms.sqlite";
/// Entries one group keeps; past it the oldest finished ones go.
const MAX_ENTRIES: i64 = 5000;

/// Each entry upgrades `user_version` N to N+1. Append only.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE room_rev (
    id INTEGER PRIMARY KEY CHECK (id = 0),
    value INTEGER NOT NULL
);
INSERT INTO room_rev (id, value) VALUES (0, 0);
CREATE TABLE entry (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    rev INTEGER NOT NULL,
    kind TEXT NOT NULL,
    group_id TEXT,
    request_id TEXT NOT NULL,
    text TEXT,
    mentions_json TEXT,
    member_id TEXT,
    member_name TEXT,
    hire INTEGER,
    from_turn_id TEXT,
    from_member_id TEXT,
    from_member_name TEXT,
    from_chat_turn_id TEXT,
    cause TEXT,
    hop INTEGER NOT NULL DEFAULT 0,
    hop_cap INTEGER NOT NULL DEFAULT 0,
    title TEXT,
    ask TEXT,
    truncated INTEGER NOT NULL DEFAULT 0,
    state TEXT,
    waiting TEXT,
    reason TEXT,
    question_json TEXT,
    can_continue INTEGER NOT NULL DEFAULT 0,
    retry_of TEXT,
    chat_id TEXT,
    chat_turn_id TEXT,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER,
    start_rev INTEGER NOT NULL DEFAULT 0,
    command_id TEXT
);
CREATE UNIQUE INDEX idx_entry_command ON entry(command_id);
CREATE INDEX idx_entry_group ON entry(group_id, seq);
CREATE INDEX idx_entry_group_rev ON entry(group_id, rev);
CREATE INDEX idx_entry_member ON entry(member_id, state);
CREATE INDEX idx_entry_state ON entry(state);
CREATE INDEX idx_entry_request ON entry(request_id);
CREATE INDEX idx_entry_from ON entry(from_turn_id);
"#,
    // Hand-offs. `reported_to` is the turn that was told how a hand-off ended;
    // empty when nobody is to be told. A request gets its row with its first
    // hand-off. `cap_turn` is the turn that tells the user about the reached
    // limit; empty when there is none to come.
    r#"
ALTER TABLE entry ADD COLUMN reported_to TEXT;
CREATE TABLE request (
    id TEXT PRIMARY KEY,
    group_id TEXT,
    hop_cap INTEGER NOT NULL,
    hand_off_cap INTEGER NOT NULL,
    capped TEXT,
    cap_turn TEXT
);
CREATE INDEX idx_request_group ON request(group_id);
CREATE INDEX idx_request_cap_due ON request(id) WHERE capped IS NOT NULL AND cap_turn IS NULL;
CREATE INDEX idx_entry_chat_turn ON entry(chat_turn_id);
CREATE INDEX idx_entry_unreported ON entry(from_turn_id)
    WHERE cause = 'handoff' AND reported_to IS NULL;
CREATE INDEX idx_entry_hand_off ON entry(created_at) WHERE cause IN ('handoff', 'cap');
CREATE INDEX idx_entry_hand_off_rev ON entry(rev) WHERE cause IN ('handoff', 'cap');
"#,
    // `posted_rev` is the `rev` under which everyone in the group could first
    // read a message or a reply. A later change of the row leaves it alone, so
    // nobody is told the same thing as new again. [`fill_posted_rev`] sets it
    // on the rows that are there.
    r#"
ALTER TABLE entry ADD COLUMN posted_rev INTEGER;
DROP INDEX idx_entry_group_rev;
CREATE INDEX idx_entry_group_posted ON entry(group_id, posted_rev);
"#,
    // Up to which `posted_rev` a member's own chat was told what the member did
    // in its other chats. A table of its own: `entry` stays as older hosts know
    // it.
    r#"
CREATE TABLE chat_mark (
    chat_id TEXT PRIMARY KEY,
    told_rev INTEGER NOT NULL
);
CREATE INDEX idx_entry_member_posted ON entry(member_id, posted_rev);
"#,
    // `follows` marks late work with the turn it goes on after; empty when that
    // is not known. `waits_for` says what a busy turn waits for when that is
    // not its member. Both are columns and no new words: an older host cannot
    // read a row with a `cause` or a `waiting` it does not know.
    r#"
ALTER TABLE entry ADD COLUMN follows TEXT;
ALTER TABLE entry ADD COLUMN waits_for TEXT;
"#,
    // The other places of its member that a group's turn looked in.
    r#"
ALTER TABLE entry ADD COLUMN looked_json TEXT;
"#,
    // How far each group was read ([`read_mark`]). What is there already counts
    // as read. `posted_rev` is on failed turns too from here on.
    r#"
CREATE TABLE group_read (
    group_id TEXT PRIMARY KEY,
    read_rev INTEGER NOT NULL
);
INSERT INTO group_read (group_id, read_rev)
    SELECT DISTINCT group_id, (SELECT value FROM room_rev) FROM entry WHERE group_id IS NOT NULL;
"#,
    // Where the member of a busy turn works, `null` for a place that is not
    // named, and how many work on a full host. They stay when the turn no
    // longer waits: only a waiting one is read with them. `waits_for` keeps its
    // one word, because an older host cannot read another.
    r#"
ALTER TABLE entry ADD COLUMN waits_in_json TEXT;
ALTER TABLE entry ADD COLUMN working INTEGER;
"#,
    // Files. A row of `file` has no `message_id` until its message is sent.
    // `files_json` is what clients are told of them, and `only_files` says that
    // the text of the message only stands for its files. `file_copy` is what the
    // host put in a member's home.
    r#"
ALTER TABLE entry ADD COLUMN files_json TEXT;
ALTER TABLE entry ADD COLUMN only_files INTEGER NOT NULL DEFAULT 0;
CREATE TABLE file (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    message_id TEXT,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    size INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_file_message ON file(message_id);
CREATE TABLE file_copy (
    file_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    PRIMARY KEY (file_id, member_id)
);
CREATE INDEX idx_file_copy_member ON file_copy(member_id);
"#,
    // Jobs that go on until they are done ([`works`]). `work_json` is the whole
    // job; the columns are what it is looked up by. A chat has one that goes
    // on. `work_id` marks a turn that is a round of one. `work_shown` has a row
    // once a screen that draws the card was connected.
    r#"
CREATE TABLE work (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    rev INTEGER NOT NULL,
    chat_id TEXT NOT NULL,
    group_id TEXT,
    state TEXT NOT NULL,
    work_json TEXT NOT NULL
);
CREATE UNIQUE INDEX idx_work_running ON work(chat_id) WHERE state IN ('working', 'waiting');
CREATE TABLE work_shown (
    id INTEGER PRIMARY KEY CHECK (id = 0),
    at INTEGER NOT NULL
);
ALTER TABLE entry ADD COLUMN work_id TEXT;
"#,
    // `ran_on_json` is what the member's chat ran on, on a turn that it took.
    r#"
ALTER TABLE entry ADD COLUMN ran_on_json TEXT;
"#,
    // `via` is the messenger the person wrote a message in, `written_at` when.
    r#"
ALTER TABLE entry ADD COLUMN via TEXT;
ALTER TABLE entry ADD COLUMN written_at INTEGER;
"#,
    // The talks with words from the messenger that nobody looked at in Troupe,
    // `member:<id>` or `group:<id>`, and who has worked on them.
    r#"
CREATE TABLE unseen_talk (
    talk TEXT PRIMARY KEY,
    rev INTEGER NOT NULL
);
CREATE TABLE unseen_by (
    member_id TEXT NOT NULL,
    talk TEXT NOT NULL,
    PRIMARY KEY (member_id, talk)
);
"#,
    // Each message of it by itself, with the chat it stands in, and up to which
    // `rev` a member was told those of a talk. No release had the two before.
    r#"
DROP TABLE unseen_talk;
DROP TABLE unseen_by;
CREATE TABLE unseen_words (
    rev INTEGER PRIMARY KEY,
    talk TEXT NOT NULL,
    chat TEXT,
    message TEXT NOT NULL
);
CREATE INDEX unseen_words_talk ON unseen_words (talk, rev);
CREATE TABLE unseen_by (
    member_id TEXT NOT NULL,
    talk TEXT NOT NULL,
    rev INTEGER NOT NULL,
    PRIMARY KEY (member_id, talk)
);
"#,
    // The routine that posted a message, on that message and on the turn that
    // answers it. A column and no new word, as above.
    r#"
ALTER TABLE entry ADD COLUMN routine_json TEXT;
CREATE INDEX idx_entry_routine ON entry(group_id, finished_at) WHERE routine_json IS NOT NULL;
"#,
    // How many times the same step came, on a turn that went in circles.
    r#"
ALTER TABLE entry ADD COLUMN times INTEGER;
"#,
    // Set on the message that begins a new topic ([`topic`]).
    r#"
ALTER TABLE entry ADD COLUMN new_topic INTEGER NOT NULL DEFAULT 0;
"#,
    // The turn began a topic, and a command that was left running stopped with that.
    r#"
ALTER TABLE entry ADD COLUMN commands_stopped INTEGER NOT NULL DEFAULT 0;
"#,
];

/// The `reason` of a turn that did not fail but began a new chat, see
/// [`RoomStore::began_new_chat`].
pub const NEW_CHAT: &str = "new_chat";

type Result<T> = rusqlite::Result<T>;

/// One page of a transcript, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub entries: Vec<Entry>,
    /// Older entries are left.
    pub has_more: bool,
}

/// Which open turns a stop is for.
#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    /// The turn and every turn it led to.
    Turn(&'a str),
    Request(&'a str),
    Group(&'a str),
    /// The turns of a job, see [`RoomStore::turns_of_job`].
    Job {
        work: &'a Work,
        /// Its chat answers the person now, and may finish that.
        answers_on: bool,
    },
    All,
}

/// The last thing posted in a group, and how many members work in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Summary {
    pub running: i64,
    pub last: Option<Posted>,
}

/// Something everyone in the group can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    pub id: String,
    pub at: i64,
    /// `None` for a person's message, and for a routine's.
    pub member: Option<PostedBy>,
    pub by_routine: bool,
    pub text: String,
    /// The member who reads it said it, in another of its chats.
    pub is_own: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedBy {
    pub id: String,
    pub name: String,
}

/// A person's or a routine's message to store.
#[derive(Debug, Clone, Copy)]
pub struct Sent<'a> {
    pub group: &'a str,
    pub text: &'a str,
    pub mentions: &'a [String],
    pub files: &'a [RoomFile],
    /// The text only stands for the files.
    pub only_files: bool,
    pub command: Option<&'a str>,
    /// Where it was written, if not in Troupe.
    pub via: Option<Via<'a>>,
    /// The routine that posts it, if none of a person.
    pub routine: Option<&'a ByRoutine>,
    /// It begins a new topic, if something was said before it.
    pub new_topic: bool,
}

pub struct RoomStore {
    db: Mutex<Connection>,
    /// The groups that are gone and whose entries are still to be deleted. No
    /// other lock is taken while this one is held.
    hidden: Mutex<HashSet<String>>,
    files: RoomFiles,
}

impl RoomStore {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&db)?;
        fill_posted_rev(&db)?;
        // The groups are read without the jobs, but not the other way round.
        if let Err(error) = works::host_started(&db) {
            log::warn!("[crew-rooms] the works of the host before are as it left them: {error}");
        }
        log::info!("[crew-rooms] store opened");
        Ok(Self {
            db: Mutex::new(db),
            hidden: Mutex::default(),
            files: RoomFiles::beside(path),
        })
    }

    /// [`Self::post_message`] without files.
    #[cfg(test)]
    pub fn post(
        &self,
        group: &str,
        text: &str,
        mentions: &[String],
        targets: Vec<Target>,
        command: Option<&str>,
        now: i64,
    ) -> Result<Vec<Entry>> {
        let sent = Sent {
            group,
            text,
            mentions,
            files: &[],
            only_files: false,
            command,
            via: None,
            routine: None,
            new_topic: false,
        };
        self.post_message(sent, targets, now)
    }

    /// Stores a message and one queued turn per target, in order, or answers
    /// what its command already stored in the group.
    pub fn post_message(
        &self,
        sent: Sent<'_>,
        targets: Vec<Target>,
        now: i64,
    ) -> Result<Vec<Entry>> {
        let Sent {
            group,
            text,
            mentions,
            command,
            via,
            routine,
            new_topic,
            ..
        } = sent;
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        if let Some(command) = command {
            let sent = read_sent(&tx, group, command)?;
            if !sent.is_empty() {
                return Ok(sent);
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO entry (id, rev, kind, group_id, request_id, text, mentions_json, created_at, command_id,
                 posted_rev, via, written_at, routine_json, new_topic)
             VALUES (?1, ?2, 'message', ?3, ?1, ?4, ?5, ?6, ?7, ?2, ?8, ?9, ?10,
                 ?11 AND EXISTS (SELECT 1 FROM entry WHERE group_id = ?3))",
            params![
                id,
                next_rev(&tx)?,
                group,
                text,
                Value::from(mentions.to_vec()).to_string(),
                now,
                command,
                via.map(|via| via.messenger),
                via.map(|via| via.written_at),
                json(routine),
                new_topic
            ],
        )?;
        files::attach(&tx, group, &id, sent.files, sent.only_files)?;
        if routine.is_none() {
            read_mark::wrote(&tx, group, &id)?;
        }
        if via.is_some() {
            let words = Written {
                talk: Talk::Group(group.to_string()),
                chat: None,
                message: id.clone(),
            };
            unseen::wrote(&tx, &words)?;
        }
        let mut ids = vec![id.clone()];
        for target in targets {
            let turn = NewTurn {
                routine: routine.cloned(),
                ..NewTurn::on_message(group, &id, target)
            };
            ids.push(insert_turn(&tx, &turn, now)?);
        }
        prune(&tx, Some(group))?;
        let entries = read_ids(&tx, &ids)?;
        tx.commit()?;
        Ok(entries)
    }

    /// The message `command` posted in `group` and the turns it queued. Empty
    /// when it posted none.
    pub fn sent(&self, group: &str, command: &str) -> Result<Vec<Entry>> {
        read_sent(&self.db.lock(), group, command)
    }

    /// The turn `command` queued to try `turn` again.
    pub fn retried(&self, turn: &str, command: &str) -> Result<Option<Turn>> {
        read_retried(&self.db.lock(), turn, command)
    }

    /// Queues one turn, or answers the retry its command already queued.
    pub fn queue(&self, turn: &NewTurn, now: i64) -> Result<Turn> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        if let (Some(tried), Some(command)) = (&turn.retry_of, &turn.command_id) {
            if let Some(retried) = read_retried(&tx, tried, command)? {
                return Ok(retried);
            }
        }
        let id = insert_turn(&tx, turn, now)?;
        prune(&tx, turn.group_id.as_deref())?;
        let queued = read_turn(&tx, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(queued)
    }

    /// The entries of `ids` that still exist, oldest first.
    pub fn entries(&self, ids: &[String]) -> Result<Vec<Entry>> {
        read_ids(&self.db.lock(), ids)
    }

    pub fn turn(&self, id: &str) -> Result<Option<Turn>> {
        read_turn(&self.db.lock(), id)
    }

    /// The text of the message `id`.
    pub fn message_text(&self, id: &str) -> Result<Option<String>> {
        self.db
            .lock()
            .query_row(
                "SELECT text FROM entry WHERE id = ?1 AND kind = 'message'",
                params![id],
                |row| row.get(0),
            )
            .optional()
    }

    /// Every queued turn, the oldest first. Who of them goes first is in
    /// [`super::who_first`].
    pub fn queued(&self) -> Result<Vec<Turn>> {
        let db = self.db.lock();
        let mut query =
            db.prepare_cached("SELECT * FROM entry WHERE state = 'queued' ORDER BY seq")?;
        let turns = query.query_map([], read_turn_row)?.collect();
        turns
    }

    /// The queued and running turns in `scope`.
    pub fn open_turns(&self, scope: Scope<'_>) -> Result<Vec<Turn>> {
        const OPEN: &str = "state IN ('queued', 'running')";
        let (sql, key) = match scope {
            Scope::Turn(id) => (
                format!(
                    "WITH RECURSIVE below(id) AS (
                         SELECT ?1
                         UNION SELECT entry.id FROM entry JOIN below ON entry.from_turn_id = below.id
                     )
                     SELECT * FROM entry WHERE id IN (SELECT id FROM below) AND {OPEN} ORDER BY seq"
                ),
                Some(id),
            ),
            Scope::Request(id) => (
                format!("SELECT * FROM entry WHERE request_id = ?1 AND {OPEN} ORDER BY seq"),
                Some(id),
            ),
            Scope::Group(id) => (
                format!("SELECT * FROM entry WHERE group_id = ?1 AND {OPEN} ORDER BY seq"),
                Some(id),
            ),
            Scope::Job { work, answers_on } => return self.open_turns_of_job(work, answers_on),
            Scope::All => (
                format!("SELECT * FROM entry WHERE {OPEN} ORDER BY seq"),
                None,
            ),
        };
        let db = self.db.lock();
        let mut query = db.prepare_cached(&sql)?;
        let turns = query
            .query_map(rusqlite::params_from_iter(key), read_turn_row)?
            .collect();
        turns
    }

    /// Whether anything belongs to the request `id`.
    pub fn has_request(&self, id: &str) -> Result<bool> {
        self.db.lock().query_row(
            "SELECT EXISTS (SELECT 1 FROM entry WHERE request_id = ?1)",
            params![id],
            |row| row.get(0),
        )
    }

    /// Takes a queued turn to run it: saved before the chat gets it, so a
    /// host that stops in between never sends it twice. `None` when it is no
    /// longer queued. What a turn reports is decided here; a replies turn with
    /// nothing left to report comes back stopped. It has no `started_at` until
    /// [`Self::begin`]: first there has to be a place for its member's agent.
    pub fn take(&self, id: &str, now: i64) -> Result<Option<Turn>> {
        self.claim_at(id, None, now)
    }

    /// [`Self::take`] and [`Self::begin`] at once.
    #[cfg(test)]
    pub fn claim(&self, id: &str, now: i64) -> Result<Option<Turn>> {
        self.claim_at(id, Some(now), now)
    }

    fn claim_at(&self, id: &str, started: Option<i64>, now: i64) -> Result<Option<Turn>> {
        self.change_and(
            id,
            "state = 'running', waiting = NULL, waits_for = NULL, started_at = ?3, start_rev = ?2",
            "state = 'queued'",
            &[&started],
            |tx, turn| hand_offs::begin_report(tx, turn, now),
        )
    }

    /// A taken turn has a place for its member's agent, which is started or
    /// asked from here on. `None` when the turn is over.
    pub fn begin(&self, id: &str, now: i64) -> Result<Option<Turn>> {
        self.change(id, "started_at = ?3", "state = 'running'", &[&now])
    }

    /// A running turn goes on in a new chat, because the one before it opens no
    /// more. The turn keeps [`NEW_CHAT`] as its reason unless it fails.
    pub fn began_new_chat(&self, id: &str) -> Result<Option<Turn>> {
        self.change(id, "reason = ?3", "state = 'running'", &[&NEW_CHAT])
    }

    /// The member's chat took a running turn.
    pub fn accepted(&self, id: &str, chat: &str) -> Result<Option<Turn>> {
        self.change(
            id,
            "chat_id = ?3, chat_turn_id = ?4",
            "state = 'running'",
            &[&chat, &chat_turn_id(id)],
        )
    }

    /// Puts a running turn that never reached the chat back. When its request
    /// reached a limit meanwhile, it ends as the queued ones did.
    pub fn requeue(&self, id: &str, wait: impl Into<Wait>, now: i64) -> Result<Option<Turn>> {
        let wait = wait.into();
        self.change_and(
            id,
            "state = 'queued', waiting = ?3, waits_for = ?4, waits_in_json = ?5, working = ?6,
             started_at = NULL",
            "state = 'running'",
            &[
                &wire_name(&wait.waiting),
                &waits::host(&wait),
                &waits::place(&wait),
                &wait.working,
            ],
            |tx, turn| hand_offs::give_back(tx, turn, now),
        )
    }

    /// What a running turn waits on the user for. `None` when that did not
    /// change or the turn is over.
    pub fn set_question(&self, id: &str, question: Option<&Value>) -> Result<Option<Turn>> {
        self.change(
            id,
            "question_json = ?3",
            "state = 'running' AND question_json IS NOT ?3",
            &[&question.map(Value::to_string)],
        )
    }

    /// Ends a turn that is in `from`. `None` when it already left it.
    pub fn finish(&self, id: &str, from: TurnState, end: End, now: i64) -> Result<Option<Turn>> {
        let times = match end {
            End::InCircles(times) => Some(times),
            _ => None,
        };
        let (state, text, reason) = match end {
            End::Done(text) => (TurnState::Done, text, None),
            End::Failed(reason) => (TurnState::Failed, None, Some(reason)),
            End::InCircles(_) => (TurnState::Failed, None, Some(WENT_IN_CIRCLES)),
            End::Stopped => (TurnState::Stopped, None, None),
        };
        let whole = text.as_deref();
        let kept = whole.map(|text| cut(text, MAX_REPLY_BYTES));
        self.change_and(
            id,
            "state = ?3, text = ?4, truncated = ?5, reason = COALESCE(?6, reason), finished_at = ?7,
             times = ?9, waiting = NULL, waits_for = NULL, question_json = NULL,
             posted_rev = CASE WHEN ?3 IN ('done', 'failed') THEN ?2 END",
            "state = ?8",
            &[
                &wire_name(&state),
                &kept,
                &(kept != whole),
                &reason,
                &now,
                &wire_name(&from),
                &times,
            ],
            // A replies turn that ends before it began is not queued again.
            |tx, turn| match (from, turn.cause) {
                (TurnState::Queued, Cause::Replies) => hand_offs::take(tx, turn).map(|_| ()),
                _ => Ok(()),
            },
        )
    }

    /// [`change_turn`] in a transaction of its own.
    fn change(
        &self,
        id: &str,
        set: &str,
        when: &str,
        values: &[&dyn rusqlite::ToSql],
    ) -> Result<Option<Turn>> {
        self.change_and(id, set, when, values, |_, _| Ok(()))
    }

    /// [`Self::change`] with what `then` changes for the changed turn.
    fn change_and(
        &self,
        id: &str,
        set: &str,
        when: &str,
        values: &[&dyn rusqlite::ToSql],
        then: impl FnOnce(&Transaction<'_>, &Turn) -> Result<()>,
    ) -> Result<Option<Turn>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let Some(turn) = change_turn(&tx, id, set, when, values)? else {
            return Ok(None);
        };
        then(&tx, &turn)?;
        let turn = read_turn(&tx, id)?;
        tx.commit()?;
        Ok(turn)
    }
}

/// Changes the turn `id` when it matches `when`, under a new `rev`.
/// `?1` is the id, `?2` the rev, and `values` follow from `?3`.
fn change_turn(
    tx: &Transaction<'_>,
    id: &str,
    set: &str,
    when: &str,
    values: &[&dyn rusqlite::ToSql],
) -> Result<Option<Turn>> {
    let rev = next_rev(tx)?;
    let mut all: Vec<&dyn rusqlite::ToSql> = vec![&id, &rev];
    all.extend_from_slice(values);
    let changed = tx.execute(
        &format!("UPDATE entry SET rev = ?2, {set} WHERE id = ?1 AND kind = 'turn' AND {when}"),
        all.as_slice(),
    )?;
    if changed == 0 {
        return Ok(None);
    }
    read_turn(tx, id)
}

fn migrate(db: &Connection) -> Result<()> {
    let version: usize = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let target = i + 1;
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", target)?;
        tx.commit()?;
        log::info!("[crew-rooms] store migrated to schema {target}");
    }
    Ok(())
}

/// Gives what was posted without a `posted_rev` its `rev`. At every open: an
/// older host opens this file too and does not know the column.
fn fill_posted_rev(db: &Connection) -> Result<()> {
    let filled = db.execute(
        "UPDATE entry SET posted_rev = rev
         WHERE posted_rev IS NULL AND (kind = 'message' OR state = 'done')",
        [],
    )?;
    if filled > 0 {
        log::info!("[crew-rooms] {filled} entries from an older host can be told");
    }
    Ok(())
}

fn next_rev(tx: &Transaction<'_>) -> Result<i64> {
    tx.query_row(
        "UPDATE room_rev SET value = value + 1 RETURNING value",
        [],
        |row| row.get(0),
    )
}

/// Queues `turn`. The turn that reports a limit can be continued while the
/// limit stands.
fn insert_turn(tx: &Transaction<'_>, turn: &NewTurn, now: i64) -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO entry (id, rev, kind, group_id, request_id, member_id, member_name, hire,
             from_turn_id, from_member_id, from_member_name, from_chat_turn_id, cause, hop,
             hop_cap, title, ask, state, retry_of, command_id, created_at, work_id, routine_json,
             can_continue)
         VALUES (?1, ?2, 'turn', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
             'queued', ?17, ?18, ?19, ?20, ?21, ?12 = 'cap' AND EXISTS (
                 SELECT 1 FROM request WHERE id = ?4 AND capped IS NOT NULL))",
        params![
            id,
            next_rev(tx)?,
            turn.group_id,
            turn.request_id,
            turn.target.member_id,
            turn.target.name,
            turn.target.hire,
            turn.from_turn_id,
            turn.from_member_id,
            turn.from_member_name,
            turn.from_chat_turn_id,
            wire_name(&turn.cause),
            turn.hop,
            turn.hop_cap,
            turn.title,
            turn.ask,
            turn.retry_of,
            turn.command_id,
            now,
            turn.work_id,
            json(turn.routine.as_ref())
        ],
    )?;
    Ok(id)
}

/// Drops the oldest entries of a group, or of the hand-offs outside one, past
/// the cap. What belongs to a request with a turn that is not over, with a job
/// that is not, or with something that is still to be told, stays. A message
/// goes with the last of its turns, which need it to be tried again, and not
/// before a person saw it when it came from their phone, so a few entries more
/// than the cap may be left.
fn prune(tx: &Transaction<'_>, group: Option<&str>) -> Result<()> {
    let held: i64 = tx.query_row(
        "SELECT COUNT(*) FROM entry WHERE group_id IS ?1",
        params![group],
        |row| row.get(0),
    )?;
    if held <= MAX_ENTRIES {
        return Ok(());
    }
    let dropped = tx.execute(
        &format!(
            "WITH kept(request_id) AS (
                 SELECT request_id FROM entry
                     WHERE state IN ('queued', 'running') AND group_id IS ?1
                 UNION SELECT request_id FROM entry AS told
                     WHERE group_id IS ?1 AND {UNREPORTED}
                     AND EXISTS (SELECT 1 FROM entry AS asker WHERE asker.id = told.from_turn_id
                                 AND asker.state IN ('done', 'failed'))
                     AND NOT EXISTS (SELECT 1 FROM request WHERE request.id = told.request_id
                                     AND capped IS NOT NULL)
                 UNION SELECT request_id FROM entry
                     WHERE group_id IS ?1 AND work_id IN (
                         SELECT id FROM work WHERE state <> 'ended')
                 UNION SELECT id FROM request
                     WHERE group_id IS ?1 AND capped IS NOT NULL AND cap_turn IS NULL),
             old AS (
                 SELECT seq FROM entry WHERE group_id IS ?1
                 AND request_id NOT IN (SELECT request_id FROM kept)
                 ORDER BY seq LIMIT ?2)
             DELETE FROM entry WHERE seq IN (SELECT seq FROM old)
             AND NOT (kind = 'message' AND EXISTS (
                 SELECT 1 FROM entry AS turn WHERE turn.request_id = entry.id
                 AND turn.kind = 'turn' AND turn.seq NOT IN (SELECT seq FROM old)))
             AND id NOT IN (SELECT message FROM unseen_words)"
        ),
        params![group, held - MAX_ENTRIES],
    )?;
    tx.execute(
        "DELETE FROM request WHERE group_id IS ?1
         AND NOT EXISTS (SELECT 1 FROM entry WHERE entry.request_id = request.id)",
        params![group],
    )?;
    log::info!(
        "[crew-rooms] dropped the {dropped} oldest entries of {}",
        group.unwrap_or("no group")
    );
    Ok(())
}

fn read_ids(db: &Connection, ids: &[String]) -> Result<Vec<Entry>> {
    let mut query =
        db.prepare_cached("SELECT * FROM entry WHERE id = ?1 AND kind IN ('message', 'turn')")?;
    let mut entries = Vec::with_capacity(ids.len());
    for id in ids {
        entries.extend(query.query_row(params![id], read_entry).optional()?);
    }
    entries.sort_by_key(Entry::seq);
    Ok(entries)
}

fn read_sent(db: &Connection, group: &str, command: &str) -> Result<Vec<Entry>> {
    let mut query = db.prepare_cached(
        "SELECT * FROM entry WHERE request_id = (
             SELECT id FROM entry WHERE command_id = ?1 AND kind = 'message' AND group_id = ?2)
         AND (kind = 'message' OR (cause = 'message' AND retry_of IS NULL AND follows IS NULL))
         ORDER BY seq",
    )?;
    let entries = query
        .query_map(params![command, group], read_entry)?
        .collect();
    entries
}

fn read_retried(db: &Connection, turn: &str, command: &str) -> Result<Option<Turn>> {
    db.query_row(
        "SELECT * FROM entry WHERE command_id = ?1 AND kind = 'turn' AND retry_of = ?2",
        params![command, turn],
        read_turn_row,
    )
    .optional()
}

fn read_turn(db: &Connection, id: &str) -> Result<Option<Turn>> {
    db.query_row(
        "SELECT * FROM entry WHERE id = ?1 AND kind = 'turn'",
        params![id],
        read_turn_row,
    )
    .optional()
}

/// An entry as clients read it.
fn read_entry(row: &Row<'_>) -> Result<Entry> {
    let kind: String = row.get("kind")?;
    if kind == "message" {
        return Ok(Entry::Message(Box::new(Message {
            id: row.get("id")?,
            seq: row.get("seq")?,
            rev: row.get("rev")?,
            group_id: row.get("group_id")?,
            at: row.get("created_at")?,
            text: row.get("text")?,
            mentions: parse(row, "mentions_json")?.unwrap_or_default(),
            files: files::files_in(row)?,
            only_files: row.get("only_files")?,
            via: row.get("via")?,
            routine: parse_mark(row, "routine_json"),
            new_topic: row.get("new_topic")?,
        })));
    }
    Ok(Entry::Turn(Box::new(read_turn_row(row)?.as_told())))
}

fn read_turn_row(row: &Row<'_>) -> Result<Turn> {
    let wait = waits::read(row)?;
    Ok(Turn {
        id: row.get("id")?,
        seq: row.get("seq")?,
        rev: row.get("rev")?,
        group_id: row.get("group_id")?,
        request_id: row.get("request_id")?,
        member_id: row.get("member_id")?,
        member_name: row.get("member_name")?,
        from_turn_id: row.get("from_turn_id")?,
        from_member_id: row.get("from_member_id")?,
        from_member_name: row.get("from_member_name")?,
        cause: word(row, "cause")?.unwrap_or(Cause::Message),
        hop: row.get("hop")?,
        hop_cap: row.get("hop_cap")?,
        title: row.get("title")?,
        ask: row.get("ask")?,
        text: row.get("text")?,
        truncated: row.get("truncated")?,
        state: word(row, "state")?.unwrap_or(TurnState::Failed),
        waiting: wait.as_ref().map(|wait| wait.waiting),
        working: wait.as_ref().and_then(|wait| wait.working),
        apps_wait: wait.as_ref().is_some_and(|wait| wait.apps_wait),
        waits_for: wait.and_then(|wait| wait.waits_for),
        reason: row.get("reason")?,
        times: row.get("times")?,
        commands_stopped: row.get("commands_stopped")?,
        question: parse(row, "question_json")?,
        can_continue: row.get("can_continue")?,
        retry_of: row.get("retry_of")?,
        follows: row.get("follows")?,
        looked_in: look_back::looked_in(row)?,
        said_rev: read_mark::said_rev(row)?,
        chat_id: row.get("chat_id")?,
        chat_turn_id: row.get("chat_turn_id")?,
        from_chat_turn_id: row.get("from_chat_turn_id")?,
        created_at: row.get("created_at")?,
        started_at: row.get("started_at")?,
        finished_at: row.get("finished_at")?,
        hire: row.get("hire")?,
        start_rev: row.get("start_rev")?,
        work_id: row.get("work_id")?,
        ran_on: parse_mark(row, "ran_on_json"),
        routine: parse_mark(row, "routine_json"),
    })
}

/// A message, or a turn that ended with a reply.
fn read_posted(row: &Row<'_>) -> Result<Posted> {
    let finished: Option<i64> = row.get("finished_at")?;
    let member: Option<String> = row.get("member_id")?;
    Ok(Posted {
        id: row.get("id")?,
        at: finished.map_or_else(|| row.get("created_at"), Ok)?,
        member: member
            .map(|id| -> Result<PostedBy> {
                Ok(PostedBy {
                    id,
                    name: row.get("member_name")?,
                })
            })
            .transpose()?,
        by_routine: is_by_routine(row)?,
        text: row.get("text")?,
        is_own: false,
    })
}

/// Whether a routine posted the message in `row`.
fn is_by_routine(row: &Row<'_>) -> Result<bool> {
    Ok(row.get_ref("routine_json")? != ValueRef::Null)
}

/// A column that holds the wire name of a unit enum.
fn word<T: DeserializeOwned>(row: &Row<'_>, column: &str) -> Result<Option<T>> {
    let name: Option<String> = row.get(column)?;
    name.map(|name| serde_json::from_value(Value::String(name)).map_err(corrupt))
        .transpose()
}

/// A column that holds JSON.
fn parse<T: DeserializeOwned>(row: &Row<'_>, column: &str) -> Result<Option<T>> {
    let json: Option<String> = row.get(column)?;
    json.map(|json| serde_json::from_str(&json).map_err(corrupt))
        .transpose()
}

/// [`parse`] of a mark that the entry can do without. One that is damaged costs
/// only itself, and not the page of the group that the entry is on.
fn parse_mark<T: DeserializeOwned>(row: &Row<'_>, column: &str) -> Option<T> {
    parse(row, column).unwrap_or_else(|_| {
        log::warn!("[crew-rooms] the {column} of an entry is damaged and left out");
        None
    })
}

fn corrupt(error: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
}

/// The start of `text` that fits `max` bytes, cut at a character boundary.
#[must_use]
pub(in crate::crew) fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
