//! Failed batches, kept as `spool/<millis>-<uuid>.json` until the ingest
//! takes them. The millisecond prefix orders the files oldest first.
//! A file holds the exact request body, so every resend carries the same
//! event `uuid`s and a duplicate delivery is a no-op downstream.

use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::sender::{SendOutcome, Transport};

/// Oldest batches are dropped past this many files.
pub const MAX_FILES: usize = 100;

/// Persist one batch body. Atomic (`tmp` + rename), so a crash never leaves
/// a half-written batch that [`drain`] would resend.
pub fn write(dir: &Path, body: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or_default();
    let id = format!("{millis:013}-{}", Uuid::new_v4());
    let tmp = dir.join(format!("{id}.tmp"));
    let path = dir.join(format!("{id}.json"));
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, &path)?;
    prune(dir, MAX_FILES);
    Ok(path)
}

/// Spooled batches, oldest first.
pub fn pending(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    files
}

/// Remove every spooled batch, used when an off switch is found.
pub fn clear(dir: &Path) {
    if dir.exists() {
        if let Err(error) = std::fs::remove_dir_all(dir) {
            tracing::warn!(target: "telemetry", %error, "could not clear the spool");
        }
    }
}

fn prune(dir: &Path, max: usize) {
    let files = pending(dir);
    let excess = files.len().saturating_sub(max);
    for path in &files[..excess] {
        let _ = std::fs::remove_file(path);
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Drained {
    pub delivered: usize,
    pub dropped: usize,
    /// Whether a batch failed and stayed, which ends the pass.
    pub stalled: bool,
}

/// Resend spooled batches oldest first. A delivered or rejected batch is
/// deleted; the first retryable failure stops the pass and keeps the rest.
pub async fn drain(dir: &Path, transport: &Transport) -> Drained {
    let mut drained = Drained::default();
    for path in pending(dir) {
        let Ok(body) = std::fs::read(&path) else {
            continue;
        };
        match transport.post(&body).await {
            SendOutcome::Delivered => {
                drained.delivered += 1;
                let _ = std::fs::remove_file(&path);
            }
            SendOutcome::Drop(reason) => {
                tracing::warn!(target: "telemetry", %reason, "spooled batch rejected, dropped");
                drained.dropped += 1;
                let _ = std::fs::remove_file(&path);
            }
            SendOutcome::Retry(_) => {
                drained.stalled = true;
                break;
            }
        }
    }
    drained
}
