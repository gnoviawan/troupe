//! The What's New store (`whats-new.json` in the app data dir), shared with the classic
//! Tauri app's plugin-store file. The JSON object keeps unknown keys; only
//! `whatsNew.lastSeenVersion` is read or replaced.

use std::path::{Path, PathBuf};

const KEY: &str = "whatsNew.lastSeenVersion";

fn read(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get(KEY).and_then(serde_json::Value::as_str).map(str::to_owned)
}

fn write(path: PathBuf, version: String) {
    std::thread::spawn(move || {
        let mut record = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text).ok())
            .unwrap_or_default();
        record.insert(KEY.to_owned(), serde_json::Value::String(version));
        match serde_json::to_vec_pretty(&record)
            .map_err(std::io::Error::other)
            .and_then(|json| crate::launcher::record::write_private(&path, &json))
        {
            Ok(()) => log::info!("[whats-new] recorded the last seen version"),
            Err(e) => log::warn!("[whats-new] cannot save the last seen version: {e}"),
        }
    });
}

/// Install the app store hook before the Rune app is built.
pub fn install(data_dir: &Path) {
    let path = data_dir.join("whats-new.json");
    let reading = path.clone();
    troupe_app::whats_new::set_store(troupe_app::whats_new::Store {
        read: std::sync::Arc::new(move || read(&reading)),
        write: std::sync::Arc::new(move |version| write(path.clone(), version)),
    });
}


#[cfg(test)]
#[path = "whats_new_tests.rs"]
mod tests;
