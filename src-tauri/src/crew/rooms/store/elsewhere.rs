//! What a member did in other chats than its own one, which is told each piece
//! of finished work once. A mark per chat says up to where it was told.

use rusqlite::{params, Connection, OptionalExtension};

use super::{read_turn_row, Result, RoomStore};
use crate::automation::initiative::is_begun_alone;
use crate::crew::rooms::model::Turn;

/// The newest finished turns whose text is read; older ones are only counted.
pub const MAX_QUOTED: usize = 8;
/// Turns that are told as going on now.
const MAX_NOW: usize = 3;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Nothing finished longer ago is told.
const MAX_AGE_MS: i64 = 14 * DAY_MS;
/// The turns of the member `?1`, hired at `?2`, that a chat other than `?3`
/// took. A row that only stands for the user's own turn in a chat is none.
const ELSEWHERE: &str = "member_id = ?1 AND hire = ?2 AND chat_id <> ?3
     AND NOT (group_id IS NULL AND cause = 'message')";

/// What a member did, and does, in its other chats.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Elsewhere {
    /// What it finished since its own chat was last told, the newest first.
    pub done: Vec<Did>,
    /// What runs, then what failed within a day and was not tried again.
    pub now: Vec<Did>,
    /// The mark of the chat.
    pub from: i64,
    /// The mark once the chat was told of `done`.
    pub until: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Did {
    /// Without its text when it is only counted.
    pub turn: Turn,
    pub asked: AskedBy,
}

/// Who asked for a turn, and for what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedBy {
    /// With the message, when it was one in a group.
    User(Option<String>),
    Teammate {
        name: Option<String>,
        title: Option<String>,
    },
    /// The member began it by itself.
    Nobody,
}

impl AskedBy {
    #[must_use]
    pub fn request(&self) -> Option<&str> {
        match self {
            Self::User(message) => message.as_deref(),
            Self::Teammate { title, .. } => title.as_deref(),
            Self::Nobody => None,
        }
    }
}

impl RoomStore {
    /// What `member`, hired at `hire`, did in other chats than its own one,
    /// `chat`. What `is_told` turns down is passed over for good.
    pub fn elsewhere(
        &self,
        member: &str,
        hire: i64,
        chat: &str,
        now: i64,
        is_told: impl Fn(&Turn) -> bool,
    ) -> Result<Elsewhere> {
        let db = self.db.lock();
        let from = db
            .query_row(
                "SELECT told_rev FROM chat_mark WHERE chat_id = ?1",
                params![chat],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let mut news = Elsewhere {
            from,
            until: from,
            ..Elsewhere::default()
        };

        let mut query = db.prepare_cached(&format!(
            "SELECT * FROM entry WHERE {ELSEWHERE} AND state = 'done'
             AND posted_rev > ?4 AND finished_at >= ?5 ORDER BY posted_rev DESC"
        ))?;
        let since = now.saturating_sub(MAX_AGE_MS);
        let mut rows = query.query(params![member, hire, chat, from, since])?;
        while let Some(row) = rows.next()? {
            news.until = news.until.max(row.get("posted_rev")?);
            let mut turn = read_turn_row(row)?;
            if !is_told(&turn) {
                continue;
            }
            if news.done.len() >= MAX_QUOTED {
                turn.text = None;
            }
            news.done.push(did(&db, turn)?);
        }

        let mut query = db.prepare_cached(&format!(
            "SELECT * FROM entry AS tried WHERE {ELSEWHERE} AND (state = 'running'
                 OR (state = 'failed' AND finished_at >= ?4 AND NOT EXISTS (
                     SELECT 1 FROM entry AS again WHERE again.request_id = tried.request_id
                     AND again.retry_of = tried.id)))
             ORDER BY state <> 'running', seq DESC"
        ))?;
        let since = now.saturating_sub(DAY_MS);
        let mut rows = query.query(params![member, hire, chat, since])?;
        while let Some(row) = rows.next()? {
            let turn = read_turn_row(row)?;
            if is_told(&turn) {
                news.now.push(did(&db, turn)?);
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

/// `turn` with who asked for it. The answers to a member's own hand-offs come
/// in a turn that goes on with what the member itself was asked.
fn did(db: &Connection, turn: Turn) -> Result<Did> {
    let teammate = db
        .prepare_cached(
            "WITH RECURSIVE up(id) AS (
                 SELECT ?1
                 UNION SELECT entry.from_turn_id FROM entry JOIN up ON entry.id = up.id
                     WHERE entry.cause = 'replies')
             SELECT from_member_name, title FROM entry
             WHERE id IN (SELECT id FROM up) AND cause = 'handoff'",
        )?
        .query_row(params![turn.id], |row| {
            Ok(AskedBy::Teammate {
                name: row.get(0)?,
                title: row.get(1)?,
            })
        })
        .optional()?;
    let asked = match teammate {
        Some(teammate) => teammate,
        None => asked_first(db, &turn.request_id)?,
    };
    Ok(Did { turn, asked })
}

/// Who began the request `id`: a message in a group, or a turn in a chat.
fn asked_first(db: &Connection, id: &str) -> Result<AskedBy> {
    let first: Option<(String, Option<String>, Option<String>)> = db
        .prepare_cached("SELECT kind, text, chat_turn_id FROM entry WHERE id = ?1")?
        .query_row(params![id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    Ok(match first {
        Some((kind, text, _)) if kind == "message" => AskedBy::User(text),
        Some((_, _, Some(turn))) if is_begun_alone(&turn) => AskedBy::Nobody,
        _ => AskedBy::User(None),
    })
}

#[cfg(test)]
#[path = "elsewhere_tests.rs"]
mod tests;
