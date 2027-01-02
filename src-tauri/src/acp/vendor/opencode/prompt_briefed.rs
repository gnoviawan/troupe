//! Which note from Troupe (`host_mcp::contract`) each OpenCode session has
//! read. OpenCode keeps the note in the session's history, so a reopened
//! session gets it again only when its text changed.

use std::path::Path;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const STORE_FILE: &str = "opencode-briefed.json";
/// The newest sessions kept. An older one gets the note once more.
const MAX_KEPT: usize = 2000;

static WRITER: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    /// Session and the digest of its note, oldest first.
    #[serde(default)]
    sessions: Vec<(String, String)>,
}

pub(super) fn digest(note: &str) -> String {
    format!("{:x}", Sha256::digest(note.trim().as_bytes()))
}

fn load(file: &Path) -> Stored {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!("[acp-opencode] {STORE_FILE} is unreadable: {error}");
            Stored::default()
        }),
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!("[acp-opencode] could not read {STORE_FILE}: {error}");
            }
            Stored::default()
        }
    }
}

/// Whether `session` has read the note with `digest`.
pub(super) fn knows(root: &Path, session: &str, digest: &str) -> bool {
    let _one = WRITER.lock();
    load(&root.join(STORE_FILE))
        .sessions
        .iter()
        .any(|(id, known)| id == session && known == digest)
}

pub(super) fn remember(root: &Path, session: &str, digest: &str) {
    let _one = WRITER.lock();
    let file = root.join(STORE_FILE);
    let mut stored = load(&file);
    stored.sessions.retain(|(id, _)| id != session);
    stored
        .sessions
        .push((session.to_string(), digest.to_string()));
    let over = stored.sessions.len().saturating_sub(MAX_KEPT);
    stored.sessions.drain(..over);
    let written = serde_json::to_vec(&stored)
        .map_err(std::io::Error::other)
        .and_then(|bytes| crate::acp::atomic_file::replace(&file, &bytes));
    if let Err(error) = written {
        log::warn!("[acp-opencode] could not save {STORE_FILE}: {error}");
    }
}
