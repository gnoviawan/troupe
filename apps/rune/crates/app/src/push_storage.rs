//! Host-scoped Web Push persistence (mirroring React `src/renderer/lib/push-storage.ts`)
//! plus atomic owner-only native notification privacy file storage and last-host tracking.
//!
//! Web records are keyed by `hostId` under `troupe.push.subscriptions` so two hosts sharing
//! a browser profile or origin never silently overwrite or unsubscribe each other's subscriptions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const PUSH_SUBSCRIPTIONS_STORAGE_KEY: &str = "troupe.push.subscriptions";
/// Legacy single-record key kept only for reading/migrating records with an explicit `hostId`.
pub const PUSH_SUBSCRIPTION_STORAGE_KEY: &str = "troupe.push.subscription";
pub const PUSH_HIDE_CONTENT_STORAGE_KEY: &str = "troupe.push.hideContent";
pub const LAST_HOST_ID_STORAGE_KEY: &str = "troupe.lastHostId";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPushSubscription {
    pub host_id: String,
    pub id: String,
    pub endpoint: String,
    #[serde(default = "default_hide_content")]
    pub hide_content: bool,
    /// Normalized URL-safe base64 VAPID public key bound to this subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    /// Cached display name for this host when subscribed (fallback if saved-hosts lookup misses).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    /// Set when another host on this browser origin replaced the PushManager subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_host_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by_host_name: Option<String>,
}

fn default_hide_content() -> bool {
    true
}

/// Normalize base64/base64url strings to unpadded URL-safe base64 for VAPID key comparisons.
pub fn normalize_b64url(raw: &str) -> String {
    raw.replace('+', "-").replace('/', "_").replace('=', "")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyPushSubscription {
    host_id: Option<String>,
    id: Option<String>,
    endpoint: Option<String>,
    hide_content: Option<bool>,
}

/// Key-value storage abstraction backed by `localStorage` on wasm32 or an in-memory map in tests.
pub trait KeyValueStore: Send + Sync {
    fn get_item(&self, key: &str) -> Option<String>;
    fn set_item(&self, key: &str, value: &str) -> Result<(), String>;
    fn remove_item(&self, key: &str) -> Result<(), String>;
}

/// Percent-encode a key component identically to `encodeURIComponent` in React's `hostKey()`.
pub(crate) fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')')
        {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// React's `hostKey(key, hostId)`.
pub(crate) fn host_key(key: &str, host_id: Option<&str>) -> String {
    match host_id.filter(|id| !id.is_empty()) {
        None | Some("local") => key.to_owned(),
        Some(id) => format!("troupe-host:{}:{key}", encode_uri_component(id)),
    }
}

/// Host-scoped storage key matching React's `hostKey('troupe.push.hideContent', hostId)`.
pub fn hide_content_storage_key(host_id: Option<&str>) -> String {
    host_key(PUSH_HIDE_CONTENT_STORAGE_KEY, host_id)
}

fn read_legacy_record(store: &dyn KeyValueStore) -> Option<(Option<String>, String, String, bool)> {
    let raw = store.get_item(PUSH_SUBSCRIPTION_STORAGE_KEY)?;
    let parsed: LegacyPushSubscription = serde_json::from_str(&raw).ok()?;
    let id = parsed.id.filter(|s| !s.is_empty())?;
    let endpoint = parsed.endpoint.filter(|s| !s.is_empty())?;
    let host_id = parsed.host_id.filter(|s| !s.is_empty());
    let hide_content = parsed.hide_content.unwrap_or(true);
    Some((host_id, id, endpoint, hide_content))
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.is_empty())
}

pub fn read_subscription_map(store: &dyn KeyValueStore) -> BTreeMap<String, StoredPushSubscription> {
    let mut result = BTreeMap::new();
    if let Some(raw) = store.get_item(PUSH_SUBSCRIPTIONS_STORAGE_KEY)
        && let Ok(parsed) = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&raw)
    {
        for (key, value) in parsed {
            if let Ok(mut entry) = serde_json::from_value::<StoredPushSubscription>(value) {
                if entry.host_id.is_empty() {
                    entry.host_id = key.clone();
                }
                entry.public_key = clean_opt(entry.public_key);
                entry.host_name = clean_opt(entry.host_name);
                entry.superseded_by_host_id = clean_opt(entry.superseded_by_host_id);
                entry.superseded_by_host_name = clean_opt(entry.superseded_by_host_name);
                if entry.host_id == key && !entry.id.is_empty() && !entry.endpoint.is_empty() {
                    result.insert(key, entry);
                }
            }
        }
    }
    if let Some((Some(host_id), id, endpoint, hide_content)) = read_legacy_record(store) {
        result.entry(host_id.clone()).or_insert(StoredPushSubscription {
            host_id,
            id,
            endpoint,
            hide_content,
            public_key: None,
            host_name: None,
            superseded_by_host_id: None,
            superseded_by_host_name: None,
        });
    }
    result
}

pub fn read_subscription_for_host(
    store: &dyn KeyValueStore,
    host_id: &str,
) -> Option<StoredPushSubscription> {
    if host_id.is_empty() {
        return None;
    }
    read_subscription_map(store).remove(host_id)
}

pub fn write_subscription(
    store: &dyn KeyValueStore,
    record: &StoredPushSubscription,
) -> Result<(), String> {
    if record.host_id.is_empty() || record.id.is_empty() || record.endpoint.is_empty() {
        return Err("Invalid push subscription storage record".into());
    }
    let mut map = read_subscription_map(store);
    map.insert(record.host_id.clone(), record.clone());
    let json = serde_json::to_string(&map).map_err(|e| e.to_string())?;
    store.set_item(PUSH_SUBSCRIPTIONS_STORAGE_KEY, &json)?;
    if let Some((Some(legacy_host), _, _, _)) = read_legacy_record(store)
        && legacy_host == record.host_id
    {
        let _ = store.remove_item(PUSH_SUBSCRIPTION_STORAGE_KEY);
    }
    Ok(())
}

pub fn clear_subscription_for_host(
    store: &dyn KeyValueStore,
    host_id: &str,
) -> Result<(), String> {
    if host_id.is_empty() {
        return Ok(());
    }
    let mut map = read_subscription_map(store);
    map.remove(host_id);
    if map.is_empty() {
        store.remove_item(PUSH_SUBSCRIPTIONS_STORAGE_KEY)?;
    } else {
        let json = serde_json::to_string(&map).map_err(|e| e.to_string())?;
        store.set_item(PUSH_SUBSCRIPTIONS_STORAGE_KEY, &json)?;
    }
    if let Some((Some(legacy_host), _, _, _)) = read_legacy_record(store)
        && legacy_host == host_id
    {
        let _ = store.remove_item(PUSH_SUBSCRIPTION_STORAGE_KEY);
    }
    Ok(())
}

/// Delete every push preference belonging to `host_id`: its subscriptions-map
/// entry (and matching legacy record), its host-scoped hide-content flag, and
/// the last-host pointer when it names this host. Saved-host removal calls this
/// before deleting the host record so no host state survives removal.
pub fn clear_host_push_prefs(store: &dyn KeyValueStore, host_id: &str) -> Result<(), String> {
    if host_id.is_empty() {
        return Ok(());
    }
    let has_record = read_subscription_map(store).contains_key(host_id)
        || matches!(read_legacy_record(store), Some((Some(host), _, _, _)) if host == host_id);
    if has_record {
        clear_subscription_for_host(store, host_id)?;
    }
    let hide_key = hide_content_storage_key(Some(host_id));
    if store.get_item(&hide_key).is_some() {
        store.remove_item(&hide_key)?;
    }
    if load_last_host_id(store).as_deref() == Some(host_id) {
        store.remove_item(LAST_HOST_ID_STORAGE_KEY)?;
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OtherEndpointOwners {
    pub owners: Vec<StoredPushSubscription>,
    pub has_unattributed_legacy: bool,
}

/// Active records owned by other hosts (or an unattributed legacy record) on `endpoint`.
pub fn find_other_active_endpoint_owners(
    store: &dyn KeyValueStore,
    exclude_host_id: &str,
    endpoint: &str,
) -> OtherEndpointOwners {
    if endpoint.is_empty() {
        return OtherEndpointOwners::default();
    }
    let map = read_subscription_map(store);
    let owners = map
        .into_values()
        .filter(|entry| {
            entry.host_id != exclude_host_id
                && entry.superseded_by_host_id.is_none()
                && entry.endpoint == endpoint
        })
        .collect();
    let has_unattributed_legacy = matches!(
        read_legacy_record(store),
        Some((None, _, legacy_endpoint, _)) if legacy_endpoint == endpoint
    );
    OtherEndpointOwners { owners, has_unattributed_legacy }
}

/// True if another active host record (or an unattributed legacy record on this origin) still owns
/// `endpoint`, so disabling `exclude_host_id` must NOT destroy the shared browser subscription.
pub fn has_other_endpoint_owner(
    store: &dyn KeyValueStore,
    exclude_host_id: &str,
    endpoint: &str,
) -> bool {
    let found = find_other_active_endpoint_owners(store, exclude_host_id, endpoint);
    !found.owners.is_empty() || found.has_unattributed_legacy
}

/// Mark active local records on `old_endpoint` owned by other hosts as superseded by `new_host_id`,
/// and remove any unattributed legacy record for that dead endpoint. Their remote hosts prune on 410.
pub fn mark_endpoint_owners_superseded(
    store: &dyn KeyValueStore,
    new_host_id: &str,
    new_host_name: &str,
    old_endpoint: &str,
) -> Result<Vec<String>, String> {
    if new_host_id.is_empty() || old_endpoint.is_empty() {
        return Ok(Vec::new());
    }
    let mut map = read_subscription_map(store);
    let mut superseded = Vec::new();
    let mut changed = false;
    for entry in map.values_mut() {
        if entry.host_id != new_host_id
            && entry.superseded_by_host_id.is_none()
            && entry.endpoint == old_endpoint
        {
            entry.superseded_by_host_id = Some(new_host_id.to_owned());
            entry.superseded_by_host_name = Some(new_host_name.to_owned());
            superseded.push(entry.host_id.clone());
            changed = true;
        }
    }
    if changed {
        let json = serde_json::to_string(&map).map_err(|e| e.to_string())?;
        store.set_item(PUSH_SUBSCRIPTIONS_STORAGE_KEY, &json)?;
    }
    if let Some((None, _, legacy_endpoint, _)) = read_legacy_record(store)
        && legacy_endpoint == old_endpoint
    {
        store.remove_item(PUSH_SUBSCRIPTION_STORAGE_KEY)?;
    }
    Ok(superseded)
}

pub fn load_hide_content_for_host(store: &dyn KeyValueStore, host_id: Option<&str>) -> Option<bool> {
    let key = hide_content_storage_key(host_id);
    if let Some(raw) = store.get_item(&key) {
        match raw.as_str() {
            "true" => return Some(true),
            "false" => return Some(false),
            _ => {}
        }
    }
    if let Some(id) = host_id
        && let Some(record) = read_subscription_for_host(store, id)
    {
        return Some(record.hide_content);
    }
    None
}

pub fn save_hide_content_for_host(
    store: &dyn KeyValueStore,
    host_id: Option<&str>,
    hide: bool,
) -> Result<(), String> {
    let key = hide_content_storage_key(host_id);
    store.set_item(&key, if hide { "true" } else { "false" })
}

pub fn load_last_host_id(store: &dyn KeyValueStore) -> Option<String> {
    store.get_item(LAST_HOST_ID_STORAGE_KEY).filter(|s| !s.trim().is_empty())
}

pub fn save_last_host_id(store: &dyn KeyValueStore, host_id: &str) -> Result<(), String> {
    if host_id.is_empty() {
        return Ok(());
    }
    store.set_item(LAST_HOST_ID_STORAGE_KEY, host_id)
}

#[cfg(target_arch = "wasm32")]
pub struct BrowserLocalStore;

#[cfg(target_arch = "wasm32")]
impl KeyValueStore for BrowserLocalStore {
    fn get_item(&self, key: &str) -> Option<String> {
        web_sys::window()?.local_storage().ok().flatten()?.get_item(key).ok().flatten()
    }

    fn set_item(&self, key: &str, value: &str) -> Result<(), String> {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or_else(|| "Browser localStorage is unavailable".to_owned())?;
        storage
            .set_item(key, value)
            .map_err(|_| format!("Browser localStorage write failed for {key}"))
    }

    fn remove_item(&self, key: &str) -> Result<(), String> {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or_else(|| "Browser localStorage is unavailable".to_owned())?;
        storage
            .remove_item(key)
            .map_err(|_| format!("Browser localStorage remove failed for {key}"))
    }
}

/// Atomic, owner-only file writer mirroring `client::device::native_file::write_root`:
/// creates parent dir (`0700`), refuses symlinks, writes temp sibling (`0600`), syncs, and renames.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_atomic_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    let dir = path.parent().ok_or_else(|| "Target file has no parent directory".to_owned())?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".push-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut created = false;
    let write = (|| -> std::io::Result<()> {
        if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(std::io::Error::other("push preference target is a symlink"));
        }
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut out = options.open(&tmp)?;
        created = true;
        out.write_all(bytes)?;
        out.sync_all()?;
        drop(out);
        if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(std::io::Error::other("push preference target is a symlink"));
        }
        fs::rename(&tmp, path)?;
        #[cfg(unix)]
        fs::File::open(dir)?.sync_all()?;
        Ok(())
    })();
    if write.is_err() && created {
        let _ = fs::remove_file(&tmp);
    }
    write.map_err(|e| e.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
pub struct NativeFileStore {
    override_path: Option<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
impl NativeFileStore {
    pub fn default_path() -> Self {
        Self { override_path: None }
    }

    #[cfg(test)]
    pub fn for_path(path: std::path::PathBuf) -> Self {
        Self { override_path: Some(path) }
    }

    fn resolved_path(&self) -> Option<std::path::PathBuf> {
        self.override_path.clone().or_else(crate::remote_hosts::push_prefs_file)
    }

    fn read_map(&self) -> BTreeMap<String, String> {
        let Some(path) = self.resolved_path() else {
            return BTreeMap::new();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return BTreeMap::new();
        };
        if let Ok(map) = serde_json::from_str::<BTreeMap<String, String>>(&text) {
            return map;
        }
        // Backward compatibility with `{ "hideContent": bool }` native file written earlier.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct LegacyNative {
            hide_content: bool,
        }
        let mut map = BTreeMap::new();
        if let Ok(legacy) = serde_json::from_str::<LegacyNative>(&text) {
            map.insert(
                PUSH_HIDE_CONTENT_STORAGE_KEY.to_owned(),
                if legacy.hide_content { "true" } else { "false" }.to_owned(),
            );
        }
        map
    }

    fn write_map(&self, map: &BTreeMap<String, String>) -> Result<(), String> {
        let Some(path) = self.resolved_path() else {
            // Headless / test runs without a configured data dir keep in-memory state only.
            return Ok(());
        };
        let bytes = serde_json::to_vec(map).map_err(|e| e.to_string())?;
        write_atomic_private(&path, &bytes)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl KeyValueStore for NativeFileStore {
    fn get_item(&self, key: &str) -> Option<String> {
        self.read_map().remove(key)
    }

    fn set_item(&self, key: &str, value: &str) -> Result<(), String> {
        let mut map = self.read_map();
        map.insert(key.to_owned(), value.to_owned());
        self.write_map(&map)
    }

    fn remove_item(&self, key: &str) -> Result<(), String> {
        let mut map = self.read_map();
        map.remove(key);
        self.write_map(&map)
    }
}

pub fn default_store() -> std::sync::Arc<dyn KeyValueStore> {
    #[cfg(target_arch = "wasm32")]
    {
        std::sync::Arc::new(BrowserLocalStore)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::sync::Arc::new(NativeFileStore::default_path())
    }
}
