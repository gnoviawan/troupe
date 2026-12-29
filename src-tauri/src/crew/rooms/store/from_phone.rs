//! The messages of a group that the user wrote in a messenger on their phone.

use rusqlite::{params, OptionalExtension};

use super::{Result, RoomStore};

impl RoomStore {
    /// The messenger that the message `id` was written in, when that was, and
    /// when it was sent to the group. `None` for one written in Troupe, and for
    /// what is no message.
    pub fn written_in(&self, id: &str) -> Result<Option<(String, i64, i64)>> {
        let db = self.db.lock();
        let written = db.query_row(
            "SELECT via, coalesce(written_at, created_at), created_at FROM entry
             WHERE id = ?1 AND kind = 'message' AND via IS NOT NULL",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        );
        written.optional()
    }

    /// The newest message of `group` that came from there.
    pub fn last_from_phone(&self, group: &str) -> Result<Option<String>> {
        let db = self.db.lock();
        let last = db.query_row(
            "SELECT id FROM entry WHERE group_id = ?1 AND kind = 'message' AND via IS NOT NULL
             ORDER BY seq DESC LIMIT 1",
            params![group],
            |row| row.get(0),
        );
        last.optional()
    }
}
