//! Sessions Troupe opened for itself: a commit message, a subagent's work, a
//! chat that is warmed up before its first message.
//!
//! The agent may store them like any other session and list them with
//! `session/list`. They are no chats of the user, so the host leaves them out
//! of what it lists. The ids are on disk: the agent lists such a session long
//! after the host that opened it is gone.

use std::io::Write;

use super::*;

/// One id per line. A line that starts with [`KEPT`] takes the id out again.
const TEMPORARY_SESSIONS_FILE: &str = "temporary-agent-sessions.txt";
const KEPT: char = '-';
/// How many ids a start keeps, the newest first.
const MAX_TEMPORARY_SESSIONS: usize = 5_000;

#[derive(Default)]
pub(super) struct TemporarySessions(Mutex<HashSet<String>>);

/// The ids `text` leaves, oldest first.
fn read_ids(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut present = HashSet::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(kept) = line.strip_prefix(KEPT) {
            if present.remove(kept) {
                ids.retain(|id| id != kept);
            }
        } else if present.insert(line.to_string()) {
            ids.push(line.to_string());
        }
    }
    ids
}

impl SessionPersistence {
    /// Read the ids the earlier runs noted. A file that cannot be read only
    /// means that such sessions are listed again.
    pub(super) fn load_temporary_sessions(&self) {
        let path = self.inner.root.join(TEMPORARY_SESSIONS_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    log::warn!("[acp-history] could not read the temporary sessions: {error}");
                }
                return;
            }
        };
        let mut ids = read_ids(&text);
        ids.drain(..ids.len().saturating_sub(MAX_TEMPORARY_SESSIONS));
        // A line a crash cut off has no end: the next id would join it.
        let cut_off = !text.is_empty() && !text.ends_with('\n');
        if cut_off || text.lines().count() > ids.len() {
            let compact: String = ids.iter().map(|id| format!("{id}\n")).collect();
            if let Err(error) = atomic_file::replace(&path, compact.as_bytes()) {
                log::warn!("[acp-history] could not compact the temporary sessions: {error}");
            }
        }
        *self.inner.temporary.0.lock() = ids.into_iter().collect();
    }

    /// Troupe opened `session_id` for itself.
    pub fn note_temporary_session(&self, session_id: &str) {
        // An id that would not read back as itself stays out.
        if session_id.trim() != session_id
            || session_id.is_empty()
            || session_id.starts_with(KEPT)
            || session_id.contains(['\n', '\r'])
        {
            return;
        }
        let mut ids = self.inner.temporary.0.lock();
        if ids.insert(session_id.to_string()) {
            self.append_temporary(&format!("{session_id}\n"));
        }
    }

    /// `session_id` became a chat of the user.
    pub fn forget_temporary_session(&self, session_id: &str) {
        let mut ids = self.inner.temporary.0.lock();
        if ids.remove(session_id) {
            self.append_temporary(&format!("{KEPT}{session_id}\n"));
        }
    }

    #[must_use]
    pub fn is_temporary_session(&self, session_id: &str) -> bool {
        self.inner.temporary.0.lock().contains(session_id)
    }

    /// The caller holds the lock on the ids, so the lines keep their order.
    fn append_temporary(&self, line: &str) {
        let path = self.inner.root.join(TEMPORARY_SESSIONS_FILE);
        let written = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(line.as_bytes()));
        if let Err(error) = written {
            log::warn!("[acp-history] could not note a temporary session: {error}");
        }
    }
}

#[cfg(test)]
#[path = "temporary_tests.rs"]
mod tests;
