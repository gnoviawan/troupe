//! The emoji that a member put on the message it heard. It stands on the turn, so
//! one that only reacted is quiet and still has it.

use rusqlite::{params, Connection};

use super::{Result, RoomStore, Turn};

/// A reaction of a member that wrote nothing with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reacted {
    pub name: String,
    pub emoji: String,
    /// What stands in the message.
    pub to: String,
}

/// So many reactions one turn is told.
const MAX_TOLD: i64 = 20;

impl RoomStore {
    /// The member of the running turn `id` put `emoji` on the message. `None` when
    /// that is not kept: the first one stays, and there is none on work that was
    /// handed on, on what a routine posted and from late work.
    pub fn reacted(&self, id: &str, emoji: &str) -> Result<Option<Turn>> {
        self.change(
            id,
            "reaction = ?3",
            "state = 'running' AND reaction IS NULL AND group_id IS NOT NULL
             AND cause = 'message' AND follows IS NULL AND routine_json IS NULL",
            &[&emoji],
        )
    }
}

/// Who only reacted in the group of `turn` after the `rev` `seen` and before it
/// started, the oldest first. Of an earlier topic there is none.
pub(super) fn since(
    db: &Connection,
    turn: &Turn,
    seen: i64,
    before_topic: i64,
) -> Result<Vec<Reacted>> {
    let mut query = db.prepare_cached(
        "SELECT turn.member_name, turn.reaction, message.text FROM entry AS turn
         JOIN entry AS message ON message.id = turn.request_id AND message.kind = 'message'
         WHERE turn.group_id = ?1 AND turn.reaction IS NOT NULL AND turn.text IS NULL
         AND turn.finished_at IS NOT NULL AND turn.rev > ?2 AND turn.rev < ?3
         AND turn.member_id <> ?4 AND message.posted_rev > ?5
         ORDER BY turn.rev DESC LIMIT ?6",
    )?;
    let told = query
        .query_map(
            params![
                turn.group_id,
                seen,
                turn.start_rev,
                turn.member_id,
                before_topic,
                MAX_TOLD
            ],
            |row| {
                Ok(Reacted {
                    name: row.get(0)?,
                    emoji: row.get(1)?,
                    to: row.get(2)?,
                })
            },
        )?
        .collect::<Result<Vec<_>>>()?;
    Ok(told.into_iter().rev().collect())
}
