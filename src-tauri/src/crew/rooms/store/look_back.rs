//! What a member can look up of its own earlier work, and which of its other
//! places a group's turn looked in.

use std::ops::ControlFlow;

use rusqlite::{named_params, Connection, OptionalExtension, Row};

use super::elsewhere::asked_by;
use super::files::names_with;
use super::{
    change_turn, is_by_routine, is_of_ai, parse, read_turn, word, AskedBy, Result, RoomStore, Turn,
};
use crate::crew::place::Place;
use crate::crew::rooms::model::TurnState;

/// Entries one look goes through.
const MAX_SCANNED: usize = 1000;
/// Entries it reads while the store is locked: the texts can be long, and the
/// queue and every open group wait for the store.
const BATCH: usize = 50;
/// What the member may find: its own turns that began, and from inside a group
/// what was posted there. Not a row that only stands for the user's own turn
/// in a chat, which the chat has itself, and not the turn that looks. That of
/// an idea the member began by itself is one of its turns, as in `elsewhere`. One
/// in which the member passed is nothing it did.
/// A message only once a turn told this chat of it, as in [`RoomStore::recent`]:
/// until then the user can take it back as read by nobody. A running turn only
/// once a chat took it, for the same reason: one that is busy after all gives it
/// back to the queue.
const FOUND: &str = "(
     (kind = 'turn' AND member_id = :member AND hire = :hire
         AND NOT (group_id IS NULL AND cause = 'message' AND chat_turn_id NOT LIKE 'idea-%-self')
         AND NOT quiet
         AND (state = 'done' OR (state = 'failed' AND started_at IS NOT NULL)
             OR (state = 'running' AND chat_id IS NOT NULL AND chat_id IS NOT :chat)))
     OR (group_id = :group
         AND ((kind = 'turn' AND state = 'done' AND text IS NOT NULL)
             OR (kind = 'message'
                 AND posted_rev <= (SELECT COALESCE(MAX(start_rev), 0) FROM entry
                     WHERE chat_id = :chat AND group_id = :group)
                 AND id NOT IN (SELECT request_id FROM entry
                     WHERE member_id = :member AND state = 'queued'
                     AND cause = 'message' AND retry_of IS NULL)))))";

/// Who looks, and from where.
#[derive(Debug, Clone, Copy)]
pub struct Look<'a> {
    pub member: &'a str,
    pub hire: i64,
    /// The chat the member looks from, and the group that chat is for.
    pub chat: &'a str,
    pub group: Option<&'a str>,
}

/// One thing that was said or done.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub id: PieceId,
    /// When it was said, or when the work ended (epoch ms).
    pub at: i64,
    pub place: Place,
    pub by: By,
    pub state: TurnState,
    pub reason: Option<String>,
    pub asked: AskedBy,
    /// The names of the files that came with the message in `asked`.
    pub files: Vec<String>,
    /// The whole of what a teammate asked for.
    pub ask: Option<String>,
    pub text: Option<String>,
}

impl Piece {
    /// Everything in it that somebody wrote.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        let said = [
            self.asked.request(),
            self.ask.as_deref(),
            self.text.as_deref(),
        ];
        let names = self.files.iter().map(String::as_str);
        said.into_iter().flatten().chain(names)
    }
}

/// An entry whose text was not read yet.
struct Unread {
    seq: i64,
    at: i64,
    group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum By {
    /// The member who looks.
    Itself,
    User,
    /// The user pressed a button that the member drew.
    Button,
    /// The user sent words that an AI wrote, the member's or a teammate's.
    Card,
    Routine,
    Teammate(String),
}

/// What a member asks for one piece by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceId {
    /// The `seq` of an entry.
    Entry(i64),
    /// The seq of a prompt in the member's chat outside a group that has this
    /// letter.
    Talk(char, u64),
    /// Which of its earlier chats with the user, 1 for the first, and the seq
    /// of a prompt there. A new topic gives no chat another number.
    Earlier(u64, u64),
}

/// The letter of the member's chats with the user.
const WITH_USER: char = 'c';

/// The letter of a place outside a group.
static TALKS: [(Place, char); 3] = [
    (Place::Personal, WITH_USER),
    (Place::Teammates, 't'),
    (Place::Initiative, 'i'),
];

impl PieceId {
    /// `None` for a group: its entries have what was said there.
    #[must_use]
    pub fn talk(place: &Place, seq: u64) -> Option<Self> {
        let (_, letter) = TALKS.iter().find(|(known, _)| known == place)?;
        Some(Self::Talk(*letter, seq))
    }

    /// `812`, `c34` or `c2-34`, also as `turn 812` and `[turn 812]`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let id = text.trim().trim_matches(['[', ']']);
        let id = id.strip_prefix("turn").unwrap_or(id).trim();
        let letter = id.chars().next()?;
        if let Some((chat, seq)) = id.strip_prefix(WITH_USER).and_then(|id| id.split_once('-')) {
            return Some(Self::Earlier(chat.parse().ok()?, seq.parse().ok()?));
        }
        if TALKS.iter().any(|(_, known)| *known == letter) {
            return Some(Self::Talk(letter, id[1..].parse().ok()?));
        }
        id.parse().ok().map(Self::Entry)
    }
}

impl std::fmt::Display for PieceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Entry(seq) => write!(f, "{seq}"),
            Self::Talk(letter, seq) => write!(f, "{letter}{seq}"),
            Self::Earlier(chat, seq) => write!(f, "{WITH_USER}{chat}-{seq}"),
        }
    }
}

impl RoomStore {
    /// Hands `found` each piece from before `before`, the newest first, until it
    /// breaks off. Nothing of a group that `may_tell` turns down is read. The
    /// store is free while `found` looks at them.
    /// Answers how far it got, `None` when nothing older is left.
    pub fn look_back(
        &self,
        look: Look<'_>,
        before: i64,
        may_tell: impl Fn(Option<&str>) -> bool,
        mut found: impl FnMut(Piece) -> ControlFlow<()>,
    ) -> Result<Option<i64>> {
        let rows = self.rows_before(look, before)?;
        for batch in rows.chunks(BATCH) {
            let told = batch.iter().filter(|row| {
                let group = row.group.as_deref();
                may_tell(group) && !group.is_some_and(|group| self.is_hidden(group))
            });
            // What changed since is read as it is now, or not found.
            let db = self.db.lock();
            let pieces = told.map(|row| Ok((row.at, read_piece(&db, look, row.seq)?)));
            let pieces: Result<Vec<_>> = pieces.collect();
            drop(db);
            for (at, piece) in pieces? {
                if piece.is_some_and(|piece| found(piece).is_break()) {
                    return Ok(Some(at));
                }
            }
        }
        let is_all = rows.len() < MAX_SCANNED;
        Ok(rows.last().filter(|_| !is_all).map(|row| row.at))
    }

    /// The newest entries from before `before` that `look` may find.
    fn rows_before(&self, look: Look<'_>, before: i64) -> Result<Vec<Unread>> {
        let db = self.db.lock();
        // The texts can be long, so they are not sorted.
        let mut query = db.prepare_cached(&format!(
            "SELECT seq, group_id, COALESCE(finished_at, created_at) AS at FROM entry
             WHERE {FOUND} AND COALESCE(finished_at, created_at) < :before
             ORDER BY at DESC, seq DESC LIMIT :limit"
        ))?;
        let limit = i64::try_from(MAX_SCANNED).unwrap_or(i64::MAX);
        let unread = |row: &Row<'_>| {
            Ok(Unread {
                seq: row.get("seq")?,
                at: row.get("at")?,
                group: row.get("group_id")?,
            })
        };
        let params = named_params! {
            ":member": look.member, ":hire": look.hire, ":chat": look.chat, ":group": look.group,
            ":before": before, ":limit": limit,
        };
        let rows = query.query_map(params, unread)?.collect();
        rows
    }

    /// The entry `seq`, when `look` may find it and `may_tell` has its group.
    pub fn piece(
        &self,
        look: Look<'_>,
        seq: i64,
        may_tell: impl Fn(Option<&str>) -> bool,
    ) -> Result<Option<Piece>> {
        let piece = read_piece(&self.db.lock(), look, seq)?;
        Ok(piece.filter(|piece| {
            let group = piece.place.group();
            may_tell(group) && !group.is_some_and(|group| self.is_hidden(group))
        }))
    }

    /// The groups the member did something for.
    pub fn worked_in(&self, member: &str, hire: i64) -> Result<Vec<String>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT DISTINCT group_id FROM entry
             WHERE member_id = ?1 AND hire = ?2 AND group_id IS NOT NULL",
        )?;
        let groups = query
            .query_map(rusqlite::params![member, hire], |row| row.get(0))?
            .collect();
        groups
    }

    /// The turn `id` looked in `places`. Answers the turn when that is new, and
    /// fails when there is no such turn.
    pub fn looked(&self, id: &str, places: &[Place]) -> Result<Option<Turn>> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let turn = read_turn(&tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let mut all = turn.looked_in;
        for place in places {
            if !all.contains(place) {
                all.push(place.clone());
            }
        }
        let json = serde_json::to_string(&all).map_err(super::corrupt)?;
        let set = "looked_json = ?3";
        let changed = change_turn(&tx, id, set, "looked_json IS NOT ?3", &[&json])?;
        tx.commit()?;
        Ok(changed)
    }
}

/// The places in the row of a turn. One a newer host knows does not hide the
/// turn.
pub(super) fn looked_in(row: &Row<'_>) -> Result<Vec<Place>> {
    let places: Option<Vec<serde_json::Value>> = parse(row, "looked_json")?;
    let places = places.into_iter().flatten();
    Ok(places
        .filter_map(|place| serde_json::from_value(place).ok())
        .collect())
}

fn read_piece(db: &Connection, look: Look<'_>, seq: i64) -> Result<Option<Piece>> {
    db.prepare_cached(&format!(
        "SELECT *, COALESCE(finished_at, created_at) AS at,
             kind = 'turn' AND member_id = :member AND hire = :hire AS is_own
         FROM entry WHERE seq = :seq AND {FOUND}"
    ))?
    .query_row(
        named_params! {
            ":member": look.member, ":hire": look.hire, ":chat": look.chat, ":group": look.group,
            ":seq": seq,
        },
        |row| piece(db, row),
    )
    .optional()
}

fn piece(db: &Connection, row: &Row<'_>) -> Result<Piece> {
    let id: String = row.get("id")?;
    let is_own: bool = row.get("is_own")?;
    let name: Option<String> = row.get("member_name")?;
    let (by, asked) = match (is_own, name) {
        (true, _) => (By::Itself, asked_by(db, &id, row)?),
        (false, Some(name)) => (By::Teammate(name), AskedBy::Unknown(None)),
        (false, None) if is_by_routine(row)? => (By::Routine, AskedBy::Unknown(None)),
        (false, None) if is_of_ai(row)? => (By::Card, AskedBy::Unknown(None)),
        (false, None) => (By::User, AskedBy::Unknown(None)),
    };
    let group: Option<String> = row.get("group_id")?;
    let place = match (group, &asked) {
        (Some(id), _) => Place::Group { id },
        (None, AskedBy::Teammate { .. }) => Place::Teammates,
        (None, AskedBy::Nobody) => Place::Initiative,
        (None, _) => Place::Personal,
    };
    // What others posted is told in the group itself, which has the files.
    let files = if is_own {
        names_with(db, &asked, row)?
    } else {
        Vec::new()
    };
    Ok(Piece {
        id: PieceId::Entry(row.get("seq")?),
        at: row.get("at")?,
        place,
        by,
        state: word(row, "state")?.unwrap_or(TurnState::Done),
        reason: row.get("reason")?,
        asked,
        files,
        ask: if is_own { row.get("ask")? } else { None },
        text: row.get("text")?,
    })
}

#[cfg(test)]
#[path = "look_back_tests.rs"]
mod tests;
