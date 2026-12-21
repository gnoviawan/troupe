//! MEMORY.md notes: bounded reads, lossless edits, and Crew invalidation.
use std::io;
use std::sync::Arc;

use notify::Watcher;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::home::{read_capped, CrewHomes, RoleText, MEMORY_FILE};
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

fn view(contents: &RoleText) -> MemoryView {
    MemoryView {
        notes: contents.text.lines().filter(|line| !line.trim().is_empty()).map(note).collect(),
        file: MEMORY_FILE,
        truncated: contents.truncated,
    }
}

impl CrewHomes {
    /// No link following; the home and bounded file read use the role checks.
    pub fn read_memory(&self, id: &MemberId) -> io::Result<RoleText> {
        let path = self.removable_home(id)?.join(MEMORY_FILE);
        match read_capped(&path) {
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

    /// Read afresh on tab open and after a Crew watch invalidation.
    pub fn member_memory(&self, id: &str) -> Result<MemoryView, CrewError> {
        let _writer = self.writer.lock();
        let id = self.memory_member(id, false)?;
        self.homes().read_memory(&id).map(|text| view(&text)).map_err(memory_error)
    }

    /// Append one note or remove the matching line, preserving every other byte.
    pub fn change_memory(&self, id: &str, change: MemoryChange<'_>) -> Result<MemoryView, CrewError> {
        let _writer = self.writer.lock();
        let id = self.memory_member(id, true)?;
        let contents = self.homes().read_memory(&id).map_err(memory_error)?;
        if contents.truncated {
            return Err(CrewError::Invalid("MEMORY.md exceeds 64 KiB; edit the file before changing notes".into()));
        }
        let text = match change {
            MemoryChange::Add(text) => {
                if text.contains(['\n', '\r']) {
                    return Err(CrewError::Invalid("a memory note must be a single line".into()));
                }
                let text = text.trim();
                if !(1..=500).contains(&text.chars().count()) {
                    return Err(CrewError::Invalid("a memory note must be 1..=500 characters".into()));
                }
                let mut next = contents.text;
                if !next.is_empty() && !next.ends_with('\n') { next.push('\n'); }
                next.push_str(&format!("- {text} <!-- crew-note:{} added:{} -->\n", uuid::Uuid::new_v4(), super::store::now_ms() / 1000));
                next
            }
            MemoryChange::Remove(id) => {
                let mut found = false;
                let next: String = contents.text.split_inclusive('\n').filter(|line| {
                    if !found && note(line.trim_end_matches(['\r', '\n'])).id == id {
                        found = true;
                        false
                    } else { true }
                }).collect();
                if !found { return Err(CrewError::Invalid("unknown memory note id".into())); }
                next
            }
        };
        self.homes().write_memory(&id, &text).map_err(memory_error)?;
        log::info!("[crew] memory changed for {id}");
        self.announce();
        Ok(view(&RoleText { text, truncated: false }))
    }

    /// Agent edits invalidate the existing Crew watch without broadcasting notes.
    pub fn watch_memory(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let result = (|| -> notify::Result<notify::RecommendedWatcher> {
            std::fs::create_dir_all(self.homes().root())?;
            let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                match event {
                    Ok(event) if !matches!(event.kind, notify::EventKind::Access(_)) && event.paths.iter().any(|path| path.file_name().is_some_and(|name| name == MEMORY_FILE)) => {
                        if let Some(store) = weak.upgrade() {
                            let _writer = store.writer.lock();
                            store.announce();
                        }
                    }
                    Err(_) => log::warn!("[crew] memory watch failed"),
                    _ => {}
                }
            })?;
            watcher.watch(self.homes().root(), notify::RecursiveMode::Recursive)?;
            Ok(watcher)
        })();
        match result {
            Ok(watcher) => *self.memory_watch.lock() = Some(watcher),
            Err(_) => log::warn!("[crew] memory watch unavailable; clients read on tab open"),
        }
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
