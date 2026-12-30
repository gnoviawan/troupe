//! MEMORY.md notes: bounded reads, lossless edits, and Crew invalidation.
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use serde::Serialize;
use sha2::{Digest, Sha256};
use troupe_protocol::ws::CrewNoteFrom;

use super::home::{open_to_append, read_capped_tail, read_start, CrewHomes, RoleText, MEMORY_FILE};
use super::tidy::is_worth_it;
use super::{CrewError, CrewStore, MemberId};
use crate::acp::atomic_file;

pub const MAX_MEMORY_BYTES: usize = 64 * 1024;
/// The most the host compares. More than it edits, so what is written into a
/// file that is too big to edit is still told.
const MAX_COMPARED: usize = 1024 * 1024;
/// How often a change starts over because the member changed the file too.
const MAX_TRIES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryNote {
    pub id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_at: Option<u64>,
    /// Who wrote it as it is now, and where. `None` when the host did not see
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<CrewNoteFrom>,
    /// The groups that keep it to themselves: it is told only in the one that
    /// is there, and nowhere when that one is gone or there are two. Empty for
    /// a note that counts everywhere.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub only_in: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    pub notes: Vec<MemoryNote>,
    pub file: &'static str,
    pub truncated: bool,
    /// There is so much that a person may ask the member to tidy up. Left out
    /// when not, as an older host does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub can_tidy: bool,
    /// The `changeId` of the change that was just made, for
    /// `crew_remembered_set`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
}

pub(super) fn note(line: &str) -> MemoryNote {
    fn marked(line: &str) -> Option<MemoryNote> {
        let (text, marker) = line.strip_prefix("- ")?.rsplit_once(" <!-- crew-note:")?;
        let (id, added) = marker.strip_suffix(" -->")?.split_once(" added:")?;
        if id.is_empty() || id.chars().any(char::is_whitespace) {
            return None;
        }
        Some(MemoryNote {
            id: id.into(),
            text: text.into(),
            added_at: Some(added.parse().ok()?),
            from: None,
            only_in: Vec::new(),
        })
    }
    marked(line).unwrap_or_else(|| MemoryNote {
        id: format!("line-{:x}", Sha256::digest(line.as_bytes())),
        text: line.into(),
        added_at: None,
        from: None,
        only_in: Vec::new(),
    })
}

/// The words of a new note, without the space around them.
pub(super) fn note_words(text: &str) -> Result<&str, CrewError> {
    let text = text.trim();
    if text
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return Err(CrewError::Invalid(
            "a memory note must be single-line text without control characters".into(),
        ));
    }
    if !(1..=500).contains(&text.chars().count()) {
        return Err(CrewError::Invalid(
            "a memory note must be 1..=500 characters".into(),
        ));
    }
    Ok(text)
}

/// The line of a note written now, with the id `id` or a new one.
pub(super) fn entry(words: &str, id: Option<String>) -> String {
    let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let now = super::store::now_ms() / 1000;
    format!("- {words} <!-- crew-note:{id} added:{now} -->")
}

/// The text of one physical line from a `split_inclusive('\n')` segment,
/// with the same ending rule as `str::lines()`: `\n` or `\r\n`, never a
/// lone `\r`.
pub(super) fn line_text(segment: &str) -> &str {
    if let Some(line) = segment.strip_suffix('\n') {
        line.strip_suffix('\r').unwrap_or(line)
    } else {
        segment
    }
}

/// The nonblank lines' notes, keyed by their physical line index, with ids
/// normalized in one pass so every id in the view is unique. A repeated
/// marker or text-derived id takes the first free `<id>#<n>` suffix.
fn note_lines(text: &str) -> Vec<(usize, MemoryNote)> {
    let mut notes: Vec<_> = text
        .split_inclusive('\n')
        .enumerate()
        .filter_map(|(index, segment)| {
            let line = line_text(segment);
            (!line.trim().is_empty()).then(|| (index, note(line)))
        })
        .collect();
    let mut used = HashSet::new();
    for (_, note) in &mut notes {
        if used.insert(note.id.clone()) {
            continue;
        }
        let base = note.id.clone();
        let mut occurrence = 2_u32;
        loop {
            let candidate = format!("{base}#{occurrence}");
            if used.insert(candidate.clone()) {
                note.id = candidate;
                break;
            }
            occurrence += 1;
        }
    }
    notes
}

fn view(contents: &RoleText) -> MemoryView {
    MemoryView {
        notes: note_lines(&contents.text)
            .into_iter()
            .map(|(_, note)| note)
            .collect(),
        file: MEMORY_FILE,
        truncated: contents.truncated,
        can_tidy: false,
        change_id: None,
    }
}

/// The whole file as text the host may change. Refused when it is over the
/// cap or not UTF-8: writing it back would lose what was not read.
fn editable(bytes: Vec<u8>) -> Result<String, CrewError> {
    if bytes.len() > MAX_MEMORY_BYTES {
        return Err(CrewError::Invalid(
            "MEMORY.md exceeds 64 KiB; edit the file before changing notes".into(),
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        CrewError::Invalid(
            "MEMORY.md is not UTF-8 text; save the file as UTF-8 before changing notes".into(),
        )
    })
}

impl CrewHomes {
    fn memory_path(&self, id: &MemberId) -> io::Result<PathBuf> {
        Ok(self.removable_home(id)?.join(MEMORY_FILE))
    }

    /// No link following; the home and bounded file read use the role
    /// checks. An oversized file reads as its newest end, so recently
    /// appended notes still reach the view and the turn block. Bytes that are
    /// not UTF-8 read as replacement characters.
    pub fn read_memory(&self, id: &MemberId) -> io::Result<RoleText> {
        match read_capped_tail(&self.memory_path(id)?, MAX_MEMORY_BYTES) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(RoleText::default()),
            result => result,
        }
    }

    /// The notes to compare with an earlier or later reading. `None` when they
    /// cannot be read, or are more than [`MAX_COMPARED`]: a part of them would
    /// look as if the rest had been removed.
    pub(super) fn notes(&self, id: &MemberId) -> Option<String> {
        let path = self.memory_path(id).ok()?;
        match read_start(&path, MAX_COMPARED + 1) {
            Ok(bytes) if bytes.len() <= MAX_COMPARED => {
                Some(String::from_utf8_lossy(&bytes).into_owned())
            }
            Ok(_) => None,
            Err(error) => (error.kind() == io::ErrorKind::NotFound).then(String::new),
        }
    }

    /// The file as it is, up to one byte over the cap.
    fn memory_bytes(&self, id: &MemberId) -> io::Result<Vec<u8>> {
        match read_start(&self.memory_path(id)?, MAX_MEMORY_BYTES + 1) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            result => result,
        }
    }

    /// Add `entry` at the end of the file, after whatever the member put there
    /// meanwhile. It is a line of its own unless that had no line end.
    /// `read` runs between the read and the write, for tests.
    fn append_memory(
        &self,
        id: &MemberId,
        entry: &str,
        read: impl FnOnce(),
    ) -> Result<(), CrewError> {
        let path = self.memory_path(id).map_err(memory_error)?;
        let is_new = !path.try_exists().map_err(memory_error)?;
        let mut file = open_to_append(&path).map_err(memory_error)?;
        let mut bytes = Vec::new();
        (&file)
            .take(MAX_MEMORY_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(memory_error)?;
        let text = editable(bytes)?;
        let line = if text.is_empty() || text.ends_with('\n') {
            format!("{entry}\n")
        } else {
            format!("\n{entry}\n")
        };
        if text.len() + line.len() > MAX_MEMORY_BYTES {
            return Err(too_large());
        }
        read();
        // One write, so a line of the member is never split.
        file.write_all(line.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(memory_error)?;
        if let Some(home) = path.parent().filter(|_| is_new) {
            atomic_file::sync_directory(home).map_err(memory_error)?;
        }
        Ok(())
    }

    /// Replace the file with `next` while it still holds `read`. Answers
    /// `false`, replacing nothing, when it changed.
    fn replace_memory(&self, id: &MemberId, read: &[u8], next: &str) -> io::Result<bool> {
        let mut changed = false;
        let path = self.memory_path(id)?;
        let replaced = atomic_file::replace_checked(&path, next.as_bytes(), || {
            changed = self.memory_bytes(id)? != read;
            if changed {
                return Err(io::Error::other("MEMORY.md changed"));
            }
            Ok(())
        });
        if changed {
            return Ok(false);
        }
        replaced.map(|()| true)
    }
}

impl CrewStore {
    /// The notes for the member itself, as in a turn.
    pub(super) fn member_notes(&self, id: &MemberId) -> Result<RoleText, CrewError> {
        self.homes().read_memory(id).map_err(memory_error)
    }

    fn memory_member(&self, id: &str, writing: bool) -> Result<MemberId, CrewError> {
        let view = self.view();
        if writing {
            if let Some(reason) = view.read_only_reason {
                return Err(CrewError::ReadOnly { reason });
            }
        }
        if view.state.member(id).is_none() {
            return Err(CrewError::UnknownMember(id.into()));
        }
        MemberId::parse(id)
    }

    /// Read afresh on tab open. Agent file edits do not notify clients.
    pub fn member_memory(&self, id: &str) -> Result<MemoryView, CrewError> {
        let _writer = self.writer.lock();
        let id = self.memory_member(id, false)?;
        let contents = self.homes().read_memory(&id).map_err(memory_error)?;
        Ok(self.memory_view(&id, &contents))
    }

    /// The notes with where each was learned and where it counts.
    fn memory_view(&self, id: &MemberId, contents: &RoleText) -> MemoryView {
        let mut view = view(contents);
        // Nobody can change a note in a file that is too big.
        view.can_tidy = !contents.truncated
            && self.writable().is_ok()
            && is_worth_it(view.notes.len(), contents.text.len());
        if let Some(hire) = self.hire_of(id) {
            let lines = contents.text.split_inclusive('\n').map(line_text);
            let raw: Vec<&str> = lines.filter(|line| !line.trim().is_empty()).collect();
            let origins = self.remembered.origins(&hire, &raw);
            let only_in = self.only_in(&hire, &contents.text, &raw);
            let told = origins.into_iter().zip(only_in);
            for (note, (from, only_in)) in view.notes.iter_mut().zip(told) {
                note.from = from;
                note.only_in = only_in;
            }
        }
        view
    }

    /// Append one note or remove the matching line, preserving every other
    /// byte. An add also keeps what the member writes at the same moment; a
    /// remove replaces the file and starts over when it sees such a change.
    pub fn change_memory(&self, id: &str, change: MemoryChange<'_>) -> Result<MemoryView, CrewError> {
        let _writer = self.writer.lock();
        let id = self.memory_member(id, true)?;
        let (was, contents) = match change {
            MemoryChange::Add(text) => {
                let (contents, entry) = self.add_note(&id, text, || {})?;
                let lines = contents.text.split_inclusive('\n');
                let was: String = lines.filter(|line| line_text(line) != entry).collect();
                (was, contents)
            }
            MemoryChange::Remove(note) => {
                let Rewritten { was, text } = self.remove_note(&id, note, || {})?;
                let truncated = false;
                (was, RoleText { text, truncated })
            }
        };
        log::info!("[crew] memory changed for {id}");
        let change_id = self.note_by_user(&id, &was, &contents.text);
        self.announce();
        Ok(MemoryView {
            change_id,
            ..self.memory_view(&id, &contents)
        })
    }

    /// The note `note_id` counts in every chat from now on, wherever the member
    /// learned it. The file stays as it is. Refused with
    /// [`CrewError::NoteChanged`] when it does not say `text`, which is what the
    /// person saw: the member may have written it anew since.
    pub fn note_everywhere(
        &self,
        id: &str,
        note_id: &str,
        text: &str,
    ) -> Result<MemoryView, CrewError> {
        let _writer = self.writer.lock();
        let id = self.memory_member(id, true)?;
        let contents = self.homes().read_memory(&id).map_err(memory_error)?;
        let notes = note_lines(&contents.text);
        let mut notes = notes.iter();
        let found = notes.find(|(_, note)| note.id == note_id && note.text == text);
        let line = found.and_then(|(at, _)| contents.text.split_inclusive('\n').nth(*at));
        let (Some(line), Some(hire)) = (line, self.hire_of(&id)) else {
            return Err(CrewError::NoteChanged);
        };
        self.count_everywhere(&hire, line_text(line));
        log::info!("[crew] a note of {id} counts everywhere from now on");
        self.announce();
        Ok(self.memory_view(&id, &contents))
    }

    /// Answers the file after the add, and the line that was added. `read` is
    /// that of `append_memory`.
    fn add_note(
        &self,
        id: &MemberId,
        text: &str,
        mut read: impl FnMut(),
    ) -> Result<(RoleText, String), CrewError> {
        let entry = entry(note_words(text)?, None);
        for _ in 0..2 * MAX_TRIES {
            let contents = self.homes().read_memory(id).map_err(memory_error)?;
            let Some(at) = contents.text.find(&entry) else {
                // Also when an editor that saves by renaming replaced the
                // file that was open for the append.
                self.homes().append_memory(id, &entry, &mut read)?;
                continue;
            };
            if at == 0 || contents.text[..at].ends_with('\n') {
                return Ok((contents, entry));
            }
            // The member's last line had no end when the note was written.
            let glued = self.homes().memory_bytes(id).map_err(memory_error)?;
            let text = editable(glued.clone())?;
            let split = text.replacen(&entry, &format!("\n{entry}"), 1);
            let fits = split.len() <= MAX_MEMORY_BYTES;
            // With no room for the line end, the note comes out again.
            let next = if fits {
                split
            } else {
                text.replacen(&entry, "", 1)
            };
            let replaced = self
                .homes()
                .replace_memory(id, &glued, &next)
                .map_err(memory_error)?;
            if replaced && !fits {
                return Err(too_large());
            }
        }
        Err(kept_changing())
    }

    /// Takes the note `note_id` out of the file. `computed` is that of
    /// [`Self::rewrite_memory`].
    fn remove_note(
        &self,
        id: &MemberId,
        note_id: &str,
        computed: impl FnMut(),
    ) -> Result<Rewritten, CrewError> {
        self.rewrite_memory(id, computed, |text| {
            let entries = note_lines(text);
            let mut matching = entries.iter().filter(|(_, note)| note.id == note_id);
            let Some((remove_index, _)) = matching.next() else {
                return Err(CrewError::Invalid("unknown memory note id".into()));
            };
            if matching.next().is_some() {
                return Err(CrewError::Invalid("ambiguous memory note id".into()));
            }
            let lines = text.split_inclusive('\n').enumerate();
            Ok(lines
                .filter_map(|(index, line)| (index != *remove_index).then_some(line))
                .collect())
        })
    }

    /// Replaces the file with what `next` makes of it, and starts over when the
    /// member changed it meanwhile. `computed` runs before each try to replace
    /// it, so a test can change it there.
    pub(super) fn rewrite_memory(
        &self,
        id: &MemberId,
        mut computed: impl FnMut(),
        next: impl Fn(&str) -> Result<String, CrewError>,
    ) -> Result<Rewritten, CrewError> {
        for _ in 0..MAX_TRIES {
            let read = self.homes().memory_bytes(id).map_err(memory_error)?;
            let was = editable(read.clone())?;
            let text = next(&was)?;
            computed();
            if self
                .homes()
                .replace_memory(id, &read, &text)
                .map_err(memory_error)?
            {
                return Ok(Rewritten { was, text });
            }
            log::info!("[crew] MEMORY.md of {id} changed during an edit; reading it again");
        }
        Err(kept_changing())
    }
}

/// The file before and after an edit of the host.
#[derive(Debug)]
pub(super) struct Rewritten {
    pub(super) was: String,
    pub(super) text: String,
}

/// Whether `text` may become the file.
pub(super) fn fits(text: &str) -> Result<(), CrewError> {
    if text.len() > MAX_MEMORY_BYTES {
        return Err(too_large());
    }
    Ok(())
}

pub enum MemoryChange<'a> {
    Add(&'a str),
    Remove(&'a str),
}

fn too_large() -> CrewError {
    CrewError::TooLarge {
        what: "MEMORY.md (bytes)".into(),
        limit: MAX_MEMORY_BYTES,
    }
}

fn memory_error(_: io::Error) -> CrewError {
    log::warn!("[crew] memory file operation failed");
    CrewError::Io("MEMORY.md could not be read or written safely".into())
}

fn kept_changing() -> CrewError {
    log::warn!("[crew] MEMORY.md kept changing during an edit");
    CrewError::Io("MEMORY.md kept changing while it was edited; try again".into())
}

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;
