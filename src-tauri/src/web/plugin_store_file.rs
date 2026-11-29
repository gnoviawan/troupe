//! A tauri-plugin-store file read and written directly, in the plugin's
//! format: one JSON object of key to value. `troupe-server` uses it to keep
//! the Tauri app's store files (`ssh-profiles.json`, `settings.json`) without
//! linking the plugin.

use std::path::Path;

use serde_json::{Map, Value};

/// The whole store file. A missing file is empty.
///
/// # Errors
/// The file cannot be read, or it is not a JSON object.
pub(crate) fn read(path: &Path) -> Result<Map<String, Value>, ReadError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(ReadError::Io(e)),
    };
    serde_json::from_slice(&bytes).map_err(ReadError::Parse)
}

/// Why a store file could not be read.
#[derive(Debug)]
pub(crate) enum ReadError {
    Io(std::io::Error),
    Parse(serde_json::Error),
}

/// Write through a flushed sibling temp file and a rename, so a crash leaves
/// either the old file or the new one.
///
/// # Errors
/// The directory, the temp file or the rename fails.
pub(crate) fn write(path: &Path, file: &Map<String, Value>) -> std::io::Result<()> {
    use std::io::Write as _;
    let bytes = serde_json::to_vec_pretty(file).map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
    let written = std::fs::File::create(&tmp)
        .and_then(|mut out| out.write_all(&bytes).and_then(|()| out.sync_all()))
        .and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}
