//! The files of a group's messages. A file is stored once its bytes are here, waits
//! for its message, and belongs to it from then on. It has no end of its own: once its
//! message is gone, however that went, [`RoomStore::dead_files`] has it, and the
//! host removes the copies, the row and the bytes, in this order.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};

use super::{parse, AskedBy, Result, RoomStore};
use crate::crew::rooms::files::{RoomFile, RoomFiles};
use crate::crew::secrets::contains_secret;

/// A file whose message is gone, or that waited for one for too long.
const DEAD: &str = "(message_id IS NULL AND created_at < ?1)
    OR (message_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM entry WHERE entry.id = file.message_id AND entry.kind = 'message'))";

/// Stands for a file whose name is not told.
const UNNAMED: &str = "a file";

/// A file and the group it was sent to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupFile {
    pub group: String,
    pub file: RoomFile,
}

/// A file that waits for its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waits {
    pub id: String,
    pub size: u64,
    pub since: i64,
}

/// A copy the host put in the home of a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCopy {
    pub file: GroupFile,
    pub member: String,
    /// The chat that was told of it last.
    pub chat: String,
}

fn read_file(row: &Row<'_>) -> Result<GroupFile> {
    let size: i64 = row.get("size")?;
    Ok(GroupFile {
        group: row.get("group_id")?,
        file: RoomFile {
            id: row.get("id")?,
            name: row.get("name")?,
            mime_type: row.get("mime")?,
            size: u64::try_from(size).unwrap_or_default(),
        },
    })
}

/// The files in the row of a message.
pub(super) fn files_in(row: &Row<'_>) -> Result<Vec<RoomFile>> {
    Ok(parse(row, "files_json")?.unwrap_or_default())
}

/// Gives the message `message` of `group` its `files`, in this order. Fails when
/// one of them is not there to be sent.
pub(super) fn attach(
    tx: &Transaction<'_>,
    group: &str,
    message: &str,
    files: &[RoomFile],
    only_files: bool,
) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    for file in files {
        let taken = tx.execute(
            "UPDATE file SET message_id = ?1
             WHERE id = ?2 AND group_id = ?3 AND message_id IS NULL",
            params![message, file.id, group],
        )?;
        if taken != 1 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
    }
    let json = serde_json::to_string(files).map_err(super::corrupt)?;
    tx.execute(
        "UPDATE entry SET files_json = ?2, only_files = ?3 WHERE id = ?1",
        params![message, json, only_files],
    )?;
    Ok(())
}

/// A deleted group sends nothing any more, so what waits for a message is dead.
pub(super) fn forget_waiting(db: &Connection, group: &str) -> Result<()> {
    db.execute(
        "UPDATE file SET message_id = '' WHERE group_id = ?1 AND message_id IS NULL",
        params![group],
    )?;
    Ok(())
}

/// The files of the message `id`, none when there is no such message.
fn files_of(db: &Connection, id: &str) -> Result<Vec<RoomFile>> {
    let files = db
        .prepare_cached("SELECT files_json FROM entry WHERE id = ?1 AND kind = 'message'")?
        .query_row(params![id], files_in)
        .optional()?;
    Ok(files.unwrap_or_default())
}

/// The names of the files that came with the words of `asked`, for the entry in
/// `row`. None where the words are not a message's: a person who hands work on
/// is quoted without the files. A name that may hold a secret is not told, and
/// the words are: phones and cameras give many files a name that looks like one.
pub(super) fn names_with(db: &Connection, asked: &AskedBy, row: &Row<'_>) -> Result<Vec<String>> {
    if !matches!(asked, AskedBy::User(_) | AskedBy::Unknown(Some(_))) {
        return Ok(Vec::new());
    }
    let request: String = row.get("request_id")?;
    let files = files_of(db, &request)?;
    let name = |file: RoomFile| {
        if contains_secret(&file.name) {
            UNNAMED.to_string()
        } else {
            file.name
        }
    };
    Ok(files.into_iter().map(name).collect())
}

impl RoomStore {
    /// The text a person wrote as the message `id`. One that only holds files
    /// has a text too, but nobody wrote that, what a routine posts was written
    /// when somebody set the routine up, and what an AI wrote is in
    /// [`Self::pressed_text`].
    pub fn typed_text(&self, id: &str) -> Result<Option<String>> {
        let db = self.db.lock();
        let text = db.query_row(
            "SELECT text FROM entry
             WHERE id = ?1 AND kind = 'message' AND only_files = 0 AND routine_json IS NULL
             AND written_by IS NULL",
            params![id],
            |row| row.get(0),
        );
        text.optional()
    }

    /// The text of the message `id`, when a person sent it and an AI wrote
    /// something of it.
    pub fn pressed_text(&self, id: &str) -> Result<Option<String>> {
        let db = self.db.lock();
        let text = db.query_row(
            "SELECT text FROM entry
             WHERE id = ?1 AND kind = 'message' AND only_files = 0 AND written_by IS NOT NULL",
            params![id],
            |row| row.get(0),
        );
        text.optional()
    }

    /// The newest `most` texts of [`Self::typed_text`], each with its group and
    /// when it was sent. With `from_phone` also those written in a messenger.
    pub fn typed_texts(&self, most: usize, from_phone: bool) -> Result<Vec<(String, String, i64)>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT group_id, text, created_at FROM entry
             WHERE kind = 'message' AND only_files = 0 AND routine_json IS NULL
             AND written_by IS NULL AND group_id IS NOT NULL AND text IS NOT NULL
             AND (via IS NULL OR ?2)
             ORDER BY seq DESC LIMIT ?1",
        )?;
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let texts = query
            .query_map(params![most, from_phone], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect();
        texts
    }

    #[must_use]
    pub fn files(&self) -> &RoomFiles {
        &self.files
    }

    /// Stores that `file` waits for a message of its group. Fails when its id is
    /// taken.
    pub fn add_file(&self, file: &GroupFile, now: i64) -> Result<()> {
        self.db.lock().execute(
            "INSERT INTO file (id, group_id, name, mime, size, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                file.file.id,
                file.group,
                file.file.name,
                file.file.mime_type,
                i64::try_from(file.file.size).unwrap_or(i64::MAX),
                now
            ],
        )?;
        Ok(())
    }

    /// The file `id`, whatever became of its message.
    pub fn file(&self, id: &str) -> Result<Option<GroupFile>> {
        self.db
            .lock()
            .query_row("SELECT * FROM file WHERE id = ?1", params![id], read_file)
            .optional()
    }

    /// The id of every file.
    pub fn file_ids(&self) -> Result<HashSet<String>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached("SELECT id FROM file")?;
        let ids = query.query_map([], |row| row.get(0))?.collect();
        ids
    }

    /// Since when the file that waits longest for its message does.
    pub fn oldest_waiting(&self) -> Result<Option<i64>> {
        self.db.lock().query_row(
            "SELECT MIN(created_at) FROM file WHERE message_id IS NULL",
            [],
            |row| row.get(0),
        )
    }

    /// The files `ids` of `group` that wait for a message, in this order.
    pub fn waiting_files(&self, group: &str, ids: &[String]) -> Result<Vec<RoomFile>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(
            "SELECT * FROM file WHERE id = ?1 AND group_id = ?2 AND message_id IS NULL",
        )?;
        let mut files = Vec::with_capacity(ids.len());
        for id in ids {
            files.extend(query.query_row(params![id, group], read_file).optional()?);
        }
        Ok(files.into_iter().map(|found| found.file).collect())
    }

    /// The file `id` when a message of `group` has it.
    pub fn sent_file(&self, group: &str, id: &str) -> Result<Option<RoomFile>> {
        let found = self
            .db
            .lock()
            .query_row(
                "SELECT file.* FROM file JOIN entry ON entry.id = file.message_id
                 WHERE file.id = ?1 AND file.group_id = ?2
                 AND entry.kind = 'message' AND entry.group_id = ?2",
                params![id, group],
                read_file,
            )
            .optional()?;
        Ok(found.map(|found| found.file))
    }

    /// The files of the message `id`, none when there is no such message.
    pub fn files_of(&self, id: &str) -> Result<Vec<RoomFile>> {
        files_of(&self.db.lock(), id)
    }

    /// The files of the message with `seq` in `group`.
    pub fn files_at(&self, group: &str, seq: i64) -> Result<Vec<RoomFile>> {
        let files = self
            .db
            .lock()
            .query_row(
                "SELECT files_json FROM entry WHERE seq = ?1 AND group_id = ?2
                 AND kind = 'message'",
                params![seq, group],
                files_in,
            )
            .optional()?;
        Ok(files.unwrap_or_default())
    }

    /// The next `limit` files that belong to no message any more, or that were
    /// stored before `waited_since` and never sent.
    pub fn dead_files(&self, waited_since: i64, limit: usize) -> Result<Vec<GroupFile>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(&format!(
            "SELECT * FROM file WHERE {DEAD} ORDER BY created_at LIMIT ?2"
        ))?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let files = query
            .query_map(params![waited_since, limit], read_file)?
            .collect();
        files
    }

    /// Whether the host may give the file `id` to a member that works in `chat`:
    /// notes the copy first, so none is ever left without a note.
    pub fn note_copy(&self, id: &str, member: &str, chat: &str) -> Result<()> {
        self.db.lock().execute(
            "INSERT INTO file_copy (file_id, member_id, chat_id) VALUES (?1, ?2, ?3)
             ON CONFLICT (file_id, member_id) DO UPDATE SET chat_id = excluded.chat_id",
            params![id, member, chat],
        )?;
        Ok(())
    }

    /// The copies of the file `id`.
    pub fn copies_of(&self, id: &str) -> Result<Vec<FileCopy>> {
        self.copies("file_copy.file_id = ?1", id)
    }

    /// The copies `member` has.
    pub fn copies_for(&self, member: &str) -> Result<Vec<FileCopy>> {
        self.copies("file_copy.member_id = ?1", member)
    }

    fn copies(&self, of: &str, key: &str) -> Result<Vec<FileCopy>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached(&format!(
            "SELECT file.*, member_id, chat_id FROM file_copy
             JOIN file ON file.id = file_copy.file_id WHERE {of}"
        ))?;
        let copies = query
            .query_map(params![key], |row| {
                Ok(FileCopy {
                    file: read_file(row)?,
                    member: row.get("member_id")?,
                    chat: row.get("chat_id")?,
                })
            })?
            .collect();
        copies
    }

    /// Everybody who has a copy of something.
    pub fn copy_holders(&self) -> Result<Vec<String>> {
        let db = self.db.lock();
        let mut query = db.prepare_cached("SELECT DISTINCT member_id FROM file_copy")?;
        let members = query.query_map([], |row| row.get(0))?.collect();
        members
    }

    pub fn copy_gone(&self, id: &str, member: &str) -> Result<()> {
        self.db.lock().execute(
            "DELETE FROM file_copy WHERE file_id = ?1 AND member_id = ?2",
            params![id, member],
        )?;
        Ok(())
    }

    /// Forgets the file `id` when it is dead still, as in [`Self::dead_files`].
    /// Answers whether it was.
    pub fn forget_dead(&self, id: &str, waited_since: i64) -> Result<bool> {
        let gone = self.db.lock().execute(
            &format!("DELETE FROM file WHERE ({DEAD}) AND id = ?2"),
            params![waited_since, id],
        )?;
        Ok(gone > 0)
    }

    /// What waits for a message of `group`.
    pub fn waiting_in(&self, group: &str) -> Result<Vec<Waits>> {
        let db = self.db.lock();
        let mut query =
            db.prepare_cached("SELECT * FROM file WHERE group_id = ?1 AND message_id IS NULL")?;
        let files = query
            .query_map(params![group], |row| {
                let GroupFile { file, .. } = read_file(row)?;
                Ok(Waits {
                    id: file.id,
                    size: file.size,
                    since: row.get("created_at")?,
                })
            })?
            .collect();
        files
    }

    /// The file `id` waits no more: it is dead, unless a message has it.
    pub fn stop_waiting(&self, id: &str) -> Result<()> {
        self.db.lock().execute(
            "UPDATE file SET message_id = '' WHERE id = ?1 AND message_id IS NULL",
            params![id],
        )?;
        Ok(())
    }

    /// The file `id` came again, so it waits for its message from now on.
    pub fn waits_again(&self, id: &str, now: i64) -> Result<()> {
        self.db.lock().execute(
            "UPDATE file SET created_at = ?2 WHERE id = ?1 AND message_id IS NULL",
            params![id, now],
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
