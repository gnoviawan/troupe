//! What a member did in other chats than its own one, which is told each piece
//! of finished work once. A mark per chat says up to where it was told.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::files::names_with;
use super::{word, Result, RoomStore};
use crate::automation::initiative::is_begun_alone;
use crate::crew::rooms::model::{Cause, TurnState};

/// The newest finished turns whose text is read; older ones are only counted.
pub const MAX_QUOTED: usize = 8;
/// Turns that are told as going on now.
const MAX_NOW: usize = 3;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Nothing finished longer ago is told.
const MAX_AGE_MS: i64 = 14 * DAY_MS;
/// The turns of the member `?1`, hired at `?2`, that are not of the chat `?3`:
/// another one took them, or they are a group's and failed before a chat did. A
/// row that only stands for the user's own turn in a chat is none, unless it is
/// that of an idea the member began by itself (`is_begun_alone`).
const ELSEWHERE: &str = "member_id = ?1 AND hire = ?2
     AND (chat_id <> ?3 OR (chat_id IS NULL AND group_id IS NOT NULL))
     AND NOT (group_id IS NULL AND cause = 'message' AND chat_turn_id NOT LIKE 'idea-%-self')";

/// What [`did`] reads. The text is not in it: it can be long. Somebody has read
/// what a turn was asked once a chat took it, and perhaps when it failed on the
/// way there.
const COLUMNS: &str = "id, seq, group_id, request_id, cause, state, reason, posted_rev,
     CASE state WHEN 'running' THEN chat_id IS NOT NULL ELSE started_at IS NOT NULL END AS was_read,
     question_json IS NOT NULL AS asks_user,
     COALESCE(finished_at, created_at) AS at";

/// What a member did, and does, in its other chats.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Elsewhere {
    /// What it finished since its own chat was last told, the newest first.
    pub done: Vec<Did>,
    /// What runs, then what failed within a day and was not tried again.
    pub now: Vec<Did>,
    /// The mark of the chat once it was told of `done`. `None` when the mark
    /// is there already.
    pub until: Option<i64>,
}

/// One turn of the member.
#[derive(Debug, Clone, PartialEq)]
pub struct Did {
    pub id: String,
    /// What a look back asks for it by.
    pub seq: i64,
    /// `None` outside a group.
    pub group_id: Option<String>,
    pub state: TurnState,
    /// It waits for an answer of the user.
    pub asks_user: bool,
    pub reason: Option<String>,
    /// When it ended, or began when it did not end yet.
    pub at: i64,
    /// What the member said. `None` for one that is only counted.
    pub text: Option<String>,
    pub asked: AskedBy,
    /// The names of the files that came with the message in `asked`.
    pub files: Vec<String>,
}

/// Who asked for a turn, and for what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedBy {
    /// With a message in a group, which this turn answers.
    User(String),
    Teammate {
        name: Option<String>,
        title: Option<String>,
    },
    /// The member began it by itself.
    Nobody,
    /// Not known, or nobody in person: a routine, or the report of a limit.
    /// With what the request was, when that is still there.
    Unknown(Option<String>),
}

impl AskedBy {
    #[must_use]
    pub fn request(&self) -> Option<&str> {
        match self {
            Self::User(message) => Some(message),
            Self::Teammate { title, .. } => title.as_deref(),
            Self::Nobody => None,
            Self::Unknown(request) => request.as_deref(),
        }
    }
}

impl RoomStore {
    /// What `member`, hired at `hire`, did in other chats than its own one,
    /// `chat`. Work of a group that `is_told` turns down is passed over: once
    /// this chat was told up to `until`, it does not hear of it any more.
    pub fn elsewhere(
        &self,
        member: &str,
        hire: i64,
        chat: &str,
        now: i64,
        is_told: impl Fn(Option<&str>) -> bool,
    ) -> Result<Elsewhere> {
        let db = self.db.lock();
        let told: Option<i64> = db
            .query_row(
                "SELECT told_rev FROM chat_mark WHERE chat_id = ?1",
                params![chat],
                |row| row.get(0),
            )
            .optional()?;
        let mut news = Elsewhere::default();

        let mut query = db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM entry WHERE {ELSEWHERE} AND state = 'done' AND NOT quiet
             AND posted_rev > ?4 AND finished_at >= ?5 ORDER BY posted_rev DESC"
        ))?;
        let since = now.saturating_sub(MAX_AGE_MS);
        let mut rows = query.query(params![member, hire, chat, told.unwrap_or(0), since])?;
        while let Some(row) = rows.next()? {
            if news.until.is_none() {
                news.until = Some(row.get("posted_rev")?);
            }
            let group: Option<String> = row.get("group_id")?;
            if is_told(group.as_deref()) {
                let is_quoted = news.done.len() < MAX_QUOTED;
                news.done.push(did(&db, row, is_quoted)?);
            }
        }

        let mut query = db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM entry AS tried WHERE {ELSEWHERE}
             AND ((state = 'running' AND started_at IS NOT NULL)
                 OR (state = 'failed' AND NOT quiet AND finished_at >= ?4 AND NOT EXISTS (
                     SELECT 1 FROM entry AS again WHERE again.request_id = tried.request_id
                     AND again.retry_of = tried.id)))
             ORDER BY state <> 'running', seq DESC"
        ))?;
        let since = now.saturating_sub(DAY_MS);
        let mut rows = query.query(params![member, hire, chat, since])?;
        while let Some(row) = rows.next()? {
            let group: Option<String> = row.get("group_id")?;
            if is_told(group.as_deref()) {
                // The user can still take back what nobody has read.
                let is_quoted = row.get("was_read")?;
                news.now.push(did(&db, row, is_quoted)?);
            }
            if news.now.len() == MAX_NOW {
                break;
            }
        }
        Ok(news)
    }

    /// `chat` was told everything up to `rev`.
    pub fn set_told(&self, chat: &str, rev: i64) -> Result<()> {
        self.db.lock().execute(
            "INSERT INTO chat_mark (chat_id, told_rev) VALUES (?1, ?2)
             ON CONFLICT(chat_id) DO UPDATE SET told_rev = excluded.told_rev",
            params![chat, rev],
        )?;
        Ok(())
    }
}

/// The turn in `row`, which has [`COLUMNS`]. One that is not quoted is only
/// counted, so what was asked and said is not read.
fn did(db: &Connection, row: &Row<'_>, is_quoted: bool) -> Result<Did> {
    let id: String = row.get("id")?;
    let group_id: Option<String> = row.get("group_id")?;
    // Work outside a group is counted by who asked for it.
    let asked = if is_quoted || group_id.is_none() {
        asked_by(db, &id, row)?
    } else {
        AskedBy::Unknown(None)
    };
    let text = if is_quoted {
        db.prepare_cached("SELECT text FROM entry WHERE id = ?1")?
            .query_row(params![id], |row| row.get(0))?
    } else {
        None
    };
    let files = names_with(db, &asked, row)?;
    Ok(Did {
        id,
        seq: row.get("seq")?,
        group_id,
        state: word(row, "state")?.unwrap_or(TurnState::Failed),
        asks_user: row.get("asks_user")?,
        reason: row.get("reason")?,
        at: row.get("at")?,
        text,
        asked,
        files,
    })
}

/// Who asked for the turn `id`. The answers to a member's own hand-offs come
/// in a turn that goes on with what the member itself was asked.
pub(super) fn asked_by(db: &Connection, id: &str, row: &Row<'_>) -> Result<AskedBy> {
    let teammate = db
        .prepare_cached(
            "WITH RECURSIVE up(id) AS (
                 SELECT ?1
                 UNION SELECT entry.from_turn_id FROM entry JOIN up ON entry.id = up.id
                     WHERE entry.cause = 'replies')
             SELECT from_member_name, title FROM entry
             WHERE id IN (SELECT id FROM up) AND cause = 'handoff'",
        )?
        .query_row(params![id], |row| {
            Ok(AskedBy::Teammate {
                name: row.get(0)?,
                title: row.get(1)?,
            })
        })
        .optional()?;
    if let Some(teammate) = teammate {
        return Ok(teammate);
    }
    // Who began the request: a message in a group, or a turn in a chat.
    let request: String = row.get("request_id")?;
    let first: Option<(String, Option<String>, Option<String>, bool)> = db
        .prepare_cached(
            "SELECT kind, text, chat_turn_id, routine_json IS NOT NULL OR written_by IS NOT NULL
             FROM entry WHERE id = ?1",
        )?
        .query_row(params![request], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .optional()?;
    let is_report = word(row, "cause")? == Some(Cause::Cap);
    Ok(match first {
        Some((kind, Some(text), _, false)) if kind == "message" && !is_report => {
            AskedBy::User(text)
        }
        Some((kind, text, ..)) if kind == "message" => AskedBy::Unknown(text),
        Some((_, _, Some(turn), _)) if is_begun_alone(&turn) => AskedBy::Nobody,
        _ => AskedBy::Unknown(None),
    })
}

#[cfg(test)]
#[path = "elsewhere_tests.rs"]
mod tests;
