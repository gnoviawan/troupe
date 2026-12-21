//! MEMORY.md notes: bounded reads, lossless edits, and Crew invalidation.
use std::collections::HashSet;
use std::io;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::home::{read_capped_tail, CrewHomes, RoleText, MEMORY_FILE};
use super::{CrewError, CrewStore, MemberId};
use crate::acp::atomic_file;

pub const MAX_MEMORY_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryNote {
    pub id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryView {
    pub notes: Vec<MemoryNote>,
    pub file: &'static str,
    pub truncated: bool,
}

fn note(line: &str) -> MemoryNote {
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
        })
    }
    marked(line).unwrap_or_else(|| MemoryNote {
        id: format!("line-{:x}", Sha256::digest(line.as_bytes())),
        text: line.into(),
        added_at: None,
    })
}

/// The text of one physical line from a `split_inclusive('\n')` segment,
/// with the same ending rule as `str::lines()`: `\n` or `\r\n`, never a
/// lone `\r`.
fn line_text(segment: &str) -> &str {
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
    }
}

impl CrewHomes {
    /// No link following; the home and bounded file read use the role
    /// checks. An oversized file reads as its newest end, so recently
    /// appended notes still reach the view and the turn block.
    pub fn read_memory(&self, id: &MemberId) -> io::Result<RoleText> {
        let path = self.removable_home(id)?.join(MEMORY_FILE);
        match read_capped_tail(&path, MAX_MEMORY_BYTES) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(RoleText::default()),
            result => result,
        }
    }

    fn write_memory(&self, id: &MemberId, text: &str) -> io::Result<()> {
        if text.len() > MAX_MEMORY_BYTES {
            return Err(io::Error::other("MEMORY.md would exceed 64 KiB"));
        }
        // Refuse existing links/devices before replacing, including broken links.
        self.read_memory(id)?;
        let path = self.removable_home(id)?.join(MEMORY_FILE);
        atomic_file::replace(&path, text.as_bytes())
    }
}

impl CrewStore {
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
        self.homes()
            .read_memory(&id)
            .map(|text| view(&text))
            .map_err(memory_error)
    }

    /// Append one note or remove the matching line, preserving every other byte.
    pub fn change_memory(&self, id: &str, change: MemoryChange<'_>) -> Result<MemoryView, CrewError> {
        let _writer = self.writer.lock();
        let id = self.memory_member(id, true)?;
        let contents = self.homes().read_memory(&id).map_err(memory_error)?;
        if contents.truncated {
            return Err(CrewError::Invalid(
                "MEMORY.md exceeds 64 KiB; edit the file before changing notes".into(),
            ));
        }
        let text = match change {
            MemoryChange::Add(text) => {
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
                let mut next = contents.text;
                if !next.is_empty() && !next.ends_with('\n') {
                    next.push('\n');
                }
                next.push_str(&format!(
                    "- {text} <!-- crew-note:{} added:{} -->\n",
                    uuid::Uuid::new_v4(),
                    super::store::now_ms() / 1000
                ));
                next
            }
            MemoryChange::Remove(id) => {
                let entries = note_lines(&contents.text);
                let mut matching = entries.iter().filter(|(_, note)| note.id == id);
                let Some((remove_index, _)) = matching.next() else {
                    return Err(CrewError::Invalid("unknown memory note id".into()));
                };
                if matching.next().is_some() {
                    return Err(CrewError::Invalid("ambiguous memory note id".into()));
                }
                let remove_index = *remove_index;
                contents
                    .text
                    .split_inclusive('\n')
                    .enumerate()
                    .filter_map(|(index, line)| (index != remove_index).then_some(line))
                    .collect()
            }
        };
        if text.len() > MAX_MEMORY_BYTES {
            return Err(CrewError::TooLarge {
                what: "MEMORY.md (bytes)".into(),
                limit: MAX_MEMORY_BYTES,
            });
        }
        self.homes().write_memory(&id, &text).map_err(memory_error)?;
        log::info!("[crew] memory changed for {id}");
        self.announce();
        Ok(view(&RoleText {
            text,
            truncated: false,
        }))
    }
}

pub enum MemoryChange<'a> {
    Add(&'a str),
    Remove(&'a str),
}

fn memory_error(_: io::Error) -> CrewError {
    log::warn!("[crew] memory file operation failed");
    CrewError::Io("MEMORY.md could not be read or written safely".into())
}

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;
