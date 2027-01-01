//! What a group shows as a whole, and that it shows nothing once it is gone.

use rusqlite::{params, OptionalExtension};
use troupe_crew_words::talks::Talk;

use super::{files, read_entry, read_mark, read_posted, unseen, Page, Result, RoomStore, Summary};

impl RoomStore {
    /// The newest entries of `group`, or those before `before`: `limit` that show,
    /// and the quiet turns between them. Otherwise a few messages that everyone
    /// heard would fill a page with nothing to read.
    pub fn page(&self, group: &str, before: Option<i64>, limit: usize) -> Result<Page> {
        if self.is_hidden(group) {
            return Ok(Page {
                entries: Vec::new(),
                has_more: false,
            });
        }
        let db = self.db.lock();
        let before = before.unwrap_or(i64::MAX);
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let next: Option<i64> = db
            .prepare_cached(
                "SELECT seq FROM entry WHERE group_id = ?1 AND seq < ?2 AND NOT quiet
                 ORDER BY seq DESC LIMIT 1 OFFSET ?3",
            )?
            .query_row(params![group, before, limit], |row| row.get(0))
            .optional()?;
        let mut query = db.prepare_cached(
            "SELECT * FROM entry WHERE group_id = ?1 AND seq < ?2 AND seq > ?3 ORDER BY seq",
        )?;
        let entries = query
            .query_map(params![group, before, next.unwrap_or(0)], read_entry)?
            .collect::<Result<Vec<_>>>()?;
        Ok(Page {
            entries,
            has_more: next.is_some(),
        })
    }

    pub fn summary(&self, group: &str) -> Result<Summary> {
        if self.is_hidden(group) {
            return Ok(Summary::default());
        }
        let db = self.db.lock();
        let running = db.query_row(
            "SELECT COUNT(*) FROM entry
             WHERE state = 'running' AND started_at IS NOT NULL AND group_id = ?1",
            params![group],
            |row| row.get(0),
        )?;
        let last = db
            .query_row(
                "SELECT * FROM entry WHERE group_id = ?1
                 AND (kind = 'message' OR (state = 'done' AND text IS NOT NULL))
                 ORDER BY posted_rev DESC LIMIT 1",
                params![group],
                read_posted,
            )
            .optional()?;
        Ok(Summary { running, last })
    }

    /// `group` is gone, so nobody reads what it said, also as long as that could
    /// not be deleted. One made later with the same id begins anew.
    pub fn hide_group(&self, group: &str) {
        self.hidden.lock().insert(group.to_string());
    }

    pub(super) fn is_hidden(&self, group: &str) -> bool {
        self.hidden.lock().contains(group)
    }

    /// Every group that something is kept of.
    pub fn group_ids(&self) -> Result<Vec<String>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT group_id FROM entry WHERE group_id IS NOT NULL
             UNION SELECT group_id FROM request WHERE group_id IS NOT NULL
             UNION SELECT group_id FROM group_read
             UNION SELECT group_id FROM file WHERE message_id IS NULL
             UNION SELECT group_id FROM work WHERE group_id IS NOT NULL
             UNION SELECT substr(talk, 7) FROM unseen_words WHERE talk LIKE 'group:%'",
        )?;
        let groups = query.query_map([], |row| row.get(0))?.collect();
        groups
    }

    /// Deletes what a group that is gone had, and shows the next one with its id
    /// again.
    pub fn delete_group(&self, group: &str) -> Result<usize> {
        let db = self.db.lock();
        files::forget_waiting(&db, group)?;
        db.execute("DELETE FROM request WHERE group_id = ?1", params![group])?;
        read_mark::forget(&db, group)?;
        unseen::forget(&db, &Talk::Group(group.to_string()))?;
        let entries = db.execute("DELETE FROM entry WHERE group_id = ?1", params![group])?;
        self.hidden.lock().remove(group);
        Ok(entries)
    }
}
