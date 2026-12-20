use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::sender::{SendOutcome, Transport};

pub const MAX_FILES: usize = 100;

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
    pub stalled: bool,
}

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
