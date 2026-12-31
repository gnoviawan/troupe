//! The owner-only native file store and the compatible saved-host file helpers.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use model::remote::SavedHosts;
use serde_json::{Map, Value};

use super::{DeviceCredentialStore, DeviceKeyRecord};

fn file_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// A store rooted at Rune's config dir; its file is `<dir>/remote/client.json`.
#[derive(Clone, Debug)]
pub struct FileDeviceStore {
    file: PathBuf,
}

impl FileDeviceStore {
    #[must_use]
    pub fn new(config_dir: &Path) -> Self {
        Self {
            file: config_dir.join("remote").join("client.json"),
        }
    }

    #[must_use]
    pub fn file(&self) -> &Path {
        &self.file
    }
}

impl DeviceCredentialStore for FileDeviceStore {
    fn load(&self, host_id: &str) -> Option<DeviceKeyRecord> {
        load_credential(&self.file, host_id)
    }

    fn save(&self, host_id: &str, record: &DeviceKeyRecord) {
        save_credential(&self.file, host_id, record);
    }

    fn try_save(&self, host_id: &str, record: &DeviceKeyRecord) -> Result<(), String> {
        try_save_credential(&self.file, host_id, record)
    }

    fn clear(&self, host_id: &str) {
        clear_credential(&self.file, host_id);
    }

    fn try_clear(&self, host_id: &str) -> Result<(), String> {
        try_clear_credential(&self.file, host_id).map_err(|e| e.to_string())
    }

    fn has_any_credential(&self) -> bool {
        credential_map(&self.file)
            .values()
            .any(|record| record.credential.is_some())
    }
}

fn read_root(file: &Path) -> Option<Map<String, Value>> {
    if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
        log::warn!("[remote] refusing symlinked client file {}", file.display());
        return None;
    }
    let data = match fs::read(file) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Map::new()),
        Err(e) => {
            log::warn!("[remote] could not read {}: {e}", file.display());
            return None;
        }
    };
    match serde_json::from_slice::<Value>(&data) {
        Ok(Value::Object(root)) => Some(root),
        _ => {
            log::warn!("[remote] ignoring unreadable client file {}", file.display());
            None
        }
    }
}

fn write_root(file: &Path, root: &Map<String, Value>) -> std::io::Result<()> {
    let Some(dir) = file.parent() else {
        return Err(std::io::Error::other("client file has no parent"));
    };
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".client-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut created = false;
    let write = (|| -> std::io::Result<()> {
        if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(std::io::Error::other("client target is a symlink"));
        }
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(not(windows))]
        let mut out = options.open(&tmp)?;
        #[cfg(windows)]
        let mut out = crate::device_windows::create(&tmp)?;
        created = true;
        out.write_all(
            &serde_json::to_vec(&Value::Object(root.clone()))
                .map_err(|e| std::io::Error::other(e.to_string()))?,
        )?;
        out.sync_all()?;
        drop(out);
        // The sync is the slow part. A symlink at the target stays in place.
        if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(std::io::Error::other("client target is a symlink"));
        }
        fs::rename(&tmp, file)?;
        #[cfg(unix)]
        fs::File::open(dir)?.sync_all()?;
        Ok(())
    })();
    if write.is_err() && created {
        let _ = fs::remove_file(&tmp);
    }
    write
}

pub(super) fn update(file: &Path, mutate: impl FnOnce(&mut Map<String, Value>)) -> std::io::Result<()> {
    let _guard = file_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut root) = read_root(file) else {
        return Err(std::io::Error::other("client file is unreadable"));
    };
    mutate(&mut root);
    write_root(file, &root)
}

/// Saved hosts are the file's original top-level shape. Credential keys live beside
/// that shape in `credentials`; old readers ignore the unknown field.
pub fn load_hosts(file: &Path) -> SavedHosts {
    let Some(root) = read_root(file) else {
        return SavedHosts::default();
    };
    serde_json::from_value(Value::Object(root)).unwrap_or_default()
}

pub fn try_save_hosts(file: &Path, hosts: &SavedHosts) -> std::io::Result<()> {
    let encoded = serde_json::to_value(hosts).map_err(|e| std::io::Error::other(e.to_string()))?;
    update(file, |root| {
        if let Value::Object(fields) = encoded {
            for (key, value) in fields {
                root.insert(key, value);
            }
        }
    })
}

pub fn save_hosts(file: &Path, hosts: &SavedHosts) {
    if let Err(e) = try_save_hosts(file, hosts) {
        log::warn!("[remote] could not write {}: {e}", file.display());
    }
}

pub fn load_credential(file: &Path, host_id: &str) -> Option<DeviceKeyRecord> {
    let root = read_root(file)?;
    root.get("credentials")?
        .get(host_id)
        .cloned()
        .and_then(|record| serde_json::from_value(record).ok())
}

pub fn try_save_credential(
    file: &Path,
    host_id: &str,
    record: &DeviceKeyRecord,
) -> Result<(), String> {
    let encoded = serde_json::to_value(record).map_err(|e| e.to_string())?;
    update(file, |root| {
        root.entry("credentials".to_owned())
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .map(|credentials| credentials.insert(host_id.to_owned(), encoded));
        root.insert("version".to_owned(), Value::from(1));
    })
    .map_err(|e| {
        log::warn!("[remote] could not write {}: {e}", file.display());
        e.to_string()
    })
}

pub fn save_credential(file: &Path, host_id: &str, record: &DeviceKeyRecord) {
    let _ = try_save_credential(file, host_id, record);
}

pub fn try_clear_credential(file: &Path, host_id: &str) -> std::io::Result<()> {
    update(file, |root| {
        if let Some(credentials) = root.get_mut("credentials").and_then(Value::as_object_mut) {
            credentials.remove(host_id);
        }
    })
}

pub fn clear_credential(file: &Path, host_id: &str) {
    if let Err(e) = try_clear_credential(file, host_id) {
        log::warn!("[remote] could not write {}: {e}", file.display());
    }
}

#[must_use]
pub fn credential_map(file: &Path) -> BTreeMap<String, DeviceKeyRecord> {
    let Some(root) = read_root(file) else {
        return BTreeMap::new();
    };
    root.get("credentials")
        .and_then(Value::as_object)
        .map(|credentials| {
            credentials
                .iter()
                .filter_map(|(host, value)| {
                    serde_json::from_value(value.clone())
                        .ok()
                        .map(|record| (host.clone(), record))
                })
                .collect()
        })
        .unwrap_or_default()
}
