//! Host-scoped Web Push persistence (mirroring React `src/renderer/lib/push-storage.ts`)
//! plus native notification privacy file storage and last-authenticated-host tracking.
//!
//! Web records are keyed by `hostId` under `troupe.push.subscriptions` so two hosts sharing
//! a browser profile or origin never overwrite or unsubscribe each other's subscriptions.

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
}

fn default_hide_content() -> bool {
    true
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

/// Percent-encode a host id identically to `encodeURIComponent` in React's `hostKey()`.
fn encode_uri_component(input: &str) -> String {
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

/// Host-scoped storage key matching React's `hostKey('troupe.push.hideContent', hostId)`.
pub fn hide_content_storage_key(host_id: Option<&str>) -> String {
    match host_id.filter(|id| !id.is_empty()) {
        None | Some("local") => PUSH_HIDE_CONTENT_STORAGE_KEY.to_owned(),
        Some(id) => format!("troupe-host:{}:{PUSH_HIDE_CONTENT_STORAGE_KEY}", encode_uri_component(id)),
    }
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

/// True if another host record (or an unattributed legacy record on this origin) still owns
/// `endpoint`, so disabling `exclude_host_id` must NOT destroy the shared browser subscription.
pub fn has_other_endpoint_owner(
    store: &dyn KeyValueStore,
    exclude_host_id: &str,
    endpoint: &str,
) -> bool {
    if endpoint.is_empty() {
        return false;
    }
    let map = read_subscription_map(store);
    for entry in map.values() {
        if entry.host_id != exclude_host_id && entry.endpoint == endpoint {
            return true;
        }
    }
    if let Some((None, _, legacy_endpoint, _)) = read_legacy_record(store)
        && legacy_endpoint == endpoint
    {
        return true;
    }
    false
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

#[cfg(not(target_arch = "wasm32"))]
pub struct NativeFileStore;

#[cfg(not(target_arch = "wasm32"))]
impl NativeFileStore {
    fn read_map(&self) -> BTreeMap<String, String> {
        let Some(path) = crate::remote_hosts::push_prefs_file() else {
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
        let Some(path) = crate::remote_hosts::push_prefs_file() else {
            // Headless / test runs without a configured data dir keep in-memory state only.
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string(map).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| e.to_string())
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
        std::sync::Arc::new(NativeFileStore)
    }
}
