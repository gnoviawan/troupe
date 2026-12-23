use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::sender::{SendOutcome, Transport};

pub const MAX_FILES: usize = 100;
/// A `.tmp` this old was left by a crash between write and rename.
pub const ORPHAN_TMP_AGE: std::time::Duration = std::time::Duration::from_secs(3600);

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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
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
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "json") && !super::crash::is_crash_file(path)
        })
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
    remove_tmp(dir, ORPHAN_TMP_AGE);
}

/// Cuts every waiting batch down to the events `keep` admits and deletes
/// half-written ones. Crash records are left to `crash::clear`.
pub fn retain(dir: &Path, keep: impl Fn(&str, &str) -> bool) {
    for path in pending(dir) {
        let kept = std::fs::read(&path)
            .ok()
            .and_then(|body| consented(&body, &keep));
        super::remove_or_warn(&path);
        if let Some(Err(error)) = kept.map(|body| write(dir, &body)) {
            tracing::warn!(target: "telemetry", %error, "could not rewrite a spooled batch");
        }
    }
    remove_tmp(dir, std::time::Duration::ZERO);
}

fn remove_tmp(dir: &Path, min_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let orphaned = path.extension().is_some_and(|ext| ext == "tmp")
            && entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age >= min_age);
        if orphaned {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Drained {
    pub delivered: usize,
    pub dropped: usize,
    pub stalled: bool,
}

/// The batch with only the events `keep` admits, `None` when none is left
/// or the file is not a batch.
fn consented(body: &[u8], keep: &impl Fn(&str, &str) -> bool) -> Option<Vec<u8>> {
    let mut parsed: serde_json::Value = serde_json::from_slice(body).ok()?;
    let batch = parsed.get_mut("batch")?.as_array_mut()?;
    batch.retain(|event| {
        let text = |key: &str| event.get(key).and_then(serde_json::Value::as_str);
        text("event").is_some_and(|name| keep(name, text("distinct_id").unwrap_or_default()))
    });
    if batch.is_empty() {
        return None;
    }
    serde_json::to_vec(&parsed).ok()
}

/// `keep` decides per event name and distinct ID under the consent in force
/// now, so a batch spooled before a tier was turned off never sends that tier.
pub async fn drain(
    dir: &Path,
    transport: &Transport,
    keep: impl Fn(&str, &str) -> bool,
) -> Drained {
    let mut drained = Drained::default();
    remove_tmp(dir, ORPHAN_TMP_AGE);
    for path in pending(dir) {
        let Ok(body) = std::fs::read(&path) else {
            continue;
        };
        match transport.post(|| consented(&body, &keep)).await {
            SendOutcome::Delivered => {
                drained.delivered += 1;
                let _ = std::fs::remove_file(&path);
            }
            SendOutcome::Withheld => {
                drained.dropped += 1;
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
