//! The entries of late work: what a member does in the group's chat once the
//! turn it was for has ended. Such an entry is a turn that answers the same
//! request and that no queue ever held. What the member missed goes by the
//! turns it was sent, so an entry like this keeps no `start_rev`.

use rusqlite::{params, OptionalExtension};

use super::ran_on::json;
use super::{change_turn, insert_turn, prune, NewTurn, Result, RoomStore, Target, Turn};

/// Late work to show.
pub struct Late<'a> {
    pub group: &'a str,
    pub member: Target,
    /// The turn it goes on after, when that is known.
    pub follows: Option<&'a Turn>,
    pub chat: &'a str,
    /// What the chat calls the turn that does it.
    pub chat_turn: &'a str,
}

impl RoomStore {
    /// Stores the entry of `late`, as running.
    pub fn open_late(&self, late: Late<'_>, now: i64) -> Result<Turn> {
        let db = self.db.lock();
        let tx = db.unchecked_transaction()?;
        let request = late.follows.map_or("", |turn| turn.request_id.as_str());
        let new = NewTurn {
            hop: late.follows.map_or(0, |turn| turn.hop),
            hop_cap: late.follows.map_or(0, |turn| turn.hop_cap),
            routine: late.follows.and_then(|turn| turn.routine.clone()),
            ..NewTurn::on_message(late.group, request, late.member)
        };
        let id = insert_turn(&tx, &new, now)?;
        // The same chat goes on, so it still runs on what that turn ran on.
        let same = late
            .follows
            .filter(|turn| turn.chat_id.as_deref() == Some(late.chat));
        let ran_on = json(same.and_then(|turn| turn.ran_on.as_ref()));
        let follows = late.follows.map_or("", |turn| turn.id.as_str());
        let turn = change_turn(
            &tx,
            &id,
            "state = 'running', chat_id = ?3, chat_turn_id = ?4, started_at = ?5, follows = ?6,
             ran_on_json = ?7,
             request_id = CASE request_id WHEN '' THEN id ELSE request_id END",
            "state = 'queued'",
            &[&late.chat, &late.chat_turn, &now, &follows, &ran_on],
        )?;
        prune(&tx, Some(late.group))?;
        tx.commit()?;
        turn.ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    /// The newest reply that the group has of `member` from `chat`.
    pub fn last_said(&self, member: &str, chat: &str) -> Result<Option<String>> {
        self.db
            .lock()
            .query_row(
                "SELECT text FROM entry WHERE member_id = ?1 AND chat_id = ?2
                 AND state = 'done' AND text IS NOT NULL ORDER BY posted_rev DESC LIMIT 1",
                params![member, chat],
                |row| row.get(0),
            )
            .optional()
    }
}
