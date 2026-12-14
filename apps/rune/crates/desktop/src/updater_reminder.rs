//! "Remind me tomorrow" on the update toast (React's `update-reminder-timestamp` in local
//! storage): the time it was pressed, kept in the data dir so a restart still holds the toast
//! back. The file holds one number and nothing else.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{Value, json};

/// The file in the data dir.
pub const FILE: &str = "update-reminder.json";
const KEY: &str = "remindedAtMs";

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Remembers where the file lives.
pub(super) fn follow(data_dir: &Path) {
    let _ = DIR.set(data_dir.to_path_buf());
}

/// When the reminder was set, epoch ms; none when never set or unreadable.
pub fn read() -> Option<f64> {
    read_from(DIR.get()?)
}

/// Records that the reminder was set at `at_ms`. A failed write is logged and the reminder
/// still holds until the app quits.
pub fn write(at_ms: f64) {
    let Some(dir) = DIR.get() else { return };
    if let Err(e) = write_to(dir, at_ms) {
        log::warn!("[updater] could not save the reminder: {}", e.kind());
    }
}

pub fn read_from(dir: &Path) -> Option<f64> {
    let bytes = std::fs::read(dir.join(FILE)).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get(KEY)?.as_f64().filter(|ms| ms.is_finite() && *ms >= 0.0)
}

pub fn write_to(dir: &Path, at_ms: f64) -> std::io::Result<()> {
    let path = dir.join(FILE);
    let staging = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&staging, json!({ KEY: at_ms }).to_string())?;
    std::fs::rename(&staging, &path)
}

#[cfg(test)]
#[path = "updater_reminder_tests.rs"]
mod tests;
