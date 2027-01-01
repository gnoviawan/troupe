//! Saved remote-host persistence, per-host offline chat cache, and host-context updates.
//!
//! The saved-host record holds public host identity and addresses only. Device
//! credential material belongs to `client::device`; removal clears only the
//! target host's credential and local cache, never another host's.

use model::acp::launch_failed::is_launch_placeholder;
use model::remote::{MIXED_CONTENT_ROUTE_REASON, SavedHost, SavedHosts};
use model::remote_cache::{LOCAL_HOST_ID, OfflineCachedChat, OfflineChatCache, extract_offline_chat};
use troupe_protocol::ws::{Route, RoutesChanged};

use crate::State;

#[cfg(target_arch = "wasm32")]
const ACTIVE_HOST_KEY: &str = "troupe.activeHostId";
/// The host that served this page, for the tab's life; React keeps it under the same key
/// (`page-host.ts`).
#[cfg(target_arch = "wasm32")]
const PAGE_HOST_KEY: &str = "troupe.pageHostId";

/// Outcome of resolving the web client's launch base URL for the restored active host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebBaseUrlResolution {
    /// Connect to this permitted URL (`origin` for local/unmatched host, or a permitted saved route).
    Url(String),
    /// The saved host has routes, but none are permitted from this secure (`https:`) page
    /// because every saved route uses `http:`. Do not attempt a forbidden mixed-content connection.
    BlockedMixedContent {
        host_id: String,
        reason: &'static str,
    },
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod store {
    #[cfg(test)]
    use std::cell::RefCell;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use super::*;

    static DIR: OnceLock<PathBuf> = OnceLock::new();
    // This thread only. A process-wide path sends every parallel `save` at this
    // test's file. A save that already passed its symlink check can then replace
    // the link during `sync_all`. That sync is slow on macOS, so the suite there
    // often loses the link.
    #[cfg(test)]
    thread_local! {
        static TEST_FILE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    /// The desktop entry points the store at its config dir before the app state is built.
    pub fn install_dir(dir: &Path) {
        let _ = DIR.set(dir.to_path_buf());
    }

    pub(crate) fn push_prefs_file() -> Option<PathBuf> {
        DIR.get().map(|dir| dir.join("remote").join("push-prefs.json"))
    }

    pub(crate) fn chat_cache_dir() -> Option<PathBuf> {
        DIR.get().map(|dir| dir.join("remote").join("chat-cache"))
    }

    pub(crate) fn file() -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(file) = TEST_FILE.with(|slot| slot.borrow().clone()) {
            return Some(file);
        }
        DIR.get().map(|dir| dir.join("remote").join("client.json"))
    }

    fn offline_chats_file() -> Option<PathBuf> {
        let client_file = file()?;
        Some(client_file.parent()?.join("offline-chats.json"))
    }

    #[cfg(test)]
    pub fn override_file(file: Option<PathBuf>) {
        TEST_FILE.with(|slot| *slot.borrow_mut() = file);
    }

    pub fn config_dir() -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(file) = TEST_FILE.with(|slot| slot.borrow().clone()) {
            return file
                .parent()
                .and_then(|p| p.parent().map(Path::to_path_buf).or_else(|| Some(p.to_path_buf())));
        }
        DIR.get().cloned()
    }

    pub fn load() -> SavedHosts {
        let Some(file) = file() else { return SavedHosts::default() };
        client::device::native_file::load_hosts(&file)
    }

    pub fn save(hosts: &SavedHosts) {
        let Some(file) = file() else { return };
        client::device::native_file::save_hosts(&file, hosts);
    }

    pub fn try_save(hosts: &SavedHosts) -> Result<(), String> {
        let Some(file) = file() else {
            return Ok(());
        };
        client::device::native_file::try_save_hosts(&file, hosts).map_err(|e| e.to_string())
    }

    /// The bytes of the file; `None` when there is no file.
    fn read_offline_bytes(file: &Path) -> Result<Option<Vec<u8>>, String> {
        if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("refusing symlinked offline chat cache {}", file.display()));
        }
        match fs::read(file) {
            Ok(data) => Ok(Some(data)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("could not read {}: {e}", file.display())),
        }
    }

    fn parse_offline_chats(file: &Path, data: Option<Vec<u8>>) -> Result<OfflineChatCache, String> {
        let Some(data) = data else {
            return Ok(OfflineChatCache::default());
        };
        serde_json::from_slice::<OfflineChatCache>(&data)
            .map_err(|e| format!("unreadable offline chat cache {}: {e}", file.display()))
    }

    fn read_offline_chats_file(file: &Path) -> Result<OfflineChatCache, String> {
        parse_offline_chats(file, read_offline_bytes(file)?)
    }

    pub fn load_offline_chats() -> OfflineChatCache {
        let Some(file) = offline_chats_file() else {
            return OfflineChatCache::default();
        };
        match read_offline_chats_file(&file) {
            Ok(cache) => cache,
            Err(e) => {
                log::warn!("[remote] {e}");
                OfflineChatCache::default()
            }
        }
    }

    pub fn try_save_offline_chats(cache: &OfflineChatCache) -> Result<(), String> {
        let Some(file) = offline_chats_file() else {
            return Ok(());
        };
        let Some(dir) = file.parent() else {
            return Err("offline chat cache path has no parent directory".to_owned());
        };
        if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("refusing to overwrite symlinked offline chat cache {}", file.display()));
        }
        let bytes = serde_json::to_vec(cache).map_err(|e| e.to_string())?;
        fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = dir.join(format!(
            ".offline-chats-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let write = (|| -> std::io::Result<()> {
            let mut out = options.open(&tmp)?;
            out.write_all(&bytes)?;
            out.sync_all()?;
            drop(out);
            if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(std::io::Error::other("offline chat cache target is a symlink"));
            }
            fs::rename(&tmp, &file)?;
            #[cfg(unix)]
            fs::File::open(dir)?.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write {
            let _ = fs::remove_file(&tmp);
            return Err(format!("could not write {}: {e}", file.display()));
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn save_offline_chats(cache: &OfflineChatCache) {
        if let Err(e) = try_save_offline_chats(cache) {
            log::warn!("[remote] {e}");
        }
    }

    /// Save the file with what `upsert` puts into it; it answers whether it put any. A file that
    /// cannot be read now stays as it is. One with no readable copy in it is replaced.
    pub fn try_upsert_offline(
        upsert: impl FnOnce(&mut OfflineChatCache) -> bool,
    ) -> Result<(), String> {
        let Some(file) = offline_chats_file() else {
            return Ok(());
        };
        let data = read_offline_bytes(&file)?;
        let mut disk = parse_offline_chats(&file, data).unwrap_or_else(|e| {
            log::warn!("[remote] {e}");
            OfflineChatCache::default()
        });
        if upsert(&mut disk) {
            try_save_offline_chats(&disk)?;
        }
        Ok(())
    }

    /// Save the file without what `delete` takes out of it; it answers whether it took any.
    pub fn try_delete_offline(
        delete: impl FnOnce(&mut OfflineChatCache) -> bool,
    ) -> Result<(), String> {
        let Some(file) = offline_chats_file() else {
            return Ok(());
        };
        let mut disk = read_offline_chats_file(&file)?;
        if delete(&mut disk) {
            try_save_offline_chats(&disk)?;
        }
        Ok(())
    }

    pub fn try_clear_credential(host_id: &str) -> Result<(), String> {
        let Some(file) = file() else {
            return Ok(());
        };
        client::device::native_file::try_clear_credential(&file, host_id)
            .map_err(|e| e.to_string())
    }

    pub fn device_store_dir() -> Option<PathBuf> {
        DIR.get().cloned()
    }
}

#[cfg(target_arch = "wasm32")]
mod store {
    use serde::Deserialize;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::JsValue;

    use super::*;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct BridgeChatRow {
        host_id: String,
        chat_id: String,
        json: String,
        #[serde(default)]
        accessed: u64,
    }

    fn local_storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    fn session_storage() -> Option<web_sys::Storage> {
        web_sys::window()?.session_storage().ok().flatten()
    }

    fn hosts_bridge() -> Option<JsValue> {
        js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("TROUPE_HOSTS"))
            .ok()
            .filter(|value| !value.is_undefined() && !value.is_null())
    }

    fn chats_bridge() -> Option<JsValue> {
        js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("TROUPE_OFFLINE_CHATS"))
            .ok()
            .filter(|value| !value.is_undefined() && !value.is_null())
    }

    pub fn load() -> SavedHosts {
        let Some(bridge) = hosts_bridge() else {
            return SavedHosts::default();
        };
        let Some(function) = js_sys::Reflect::get(&bridge, &JsValue::from_str("snapshotJson"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        else {
            return SavedHosts::default();
        };
        let Some(text) = function.call0(&bridge).ok().and_then(|v| v.as_string()) else {
            return SavedHosts::default();
        };
        match serde_json::from_str(&text) {
            Ok(hosts) => hosts,
            Err(e) => {
                log::warn!("[remote] ignoring unreadable saved hosts snapshot from IndexedDB: {e}");
                SavedHosts::default()
            }
        }
    }

    pub fn save_host(host: &SavedHost) {
        let Ok(text) = serde_json::to_string(host) else {
            log::warn!("[remote] could not serialize saved host {}", host.id);
            return;
        };
        let Some(bridge) = hosts_bridge() else {
            log::warn!("[remote] saved host bridge unavailable; cannot persist {}", host.id);
            return;
        };
        let Ok(function) = js_sys::Reflect::get(&bridge, &JsValue::from_str("put"))
            .and_then(|v| v.dyn_into::<js_sys::Function>())
        else {
            log::warn!("[remote] saved host bridge put() unavailable");
            return;
        };
        if function.call1(&bridge, &JsValue::from_str(&text)).is_err() {
            log::warn!("[remote] failed to persist saved host {} to IndexedDB", host.id);
        }
    }

    pub async fn save_host_async(host: &SavedHost) -> Result<(), String> {
        let Ok(text) = serde_json::to_string(host) else {
            return Err("Could not serialize saved host".to_owned());
        };
        let Some(bridge) = hosts_bridge() else {
            return Err("Saved host store is unavailable".to_owned());
        };
        let function = js_sys::Reflect::get(&bridge, &JsValue::from_str("putAsync"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| "Saved host durable write is unavailable".to_owned())?;
        let value = function
            .call1(&bridge, &JsValue::from_str(&text))
            .map_err(|_| "Could not start saved host write".to_owned())?;
        let promise = value
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| "Saved host write did not return a promise".to_owned())?;
        wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .map_err(|_| "IndexedDB failed to persist the saved host".to_owned())?;
        Ok(())
    }

    pub async fn delete_host_async(host_id: &str) -> Result<(), String> {
        let Some(bridge) = hosts_bridge() else {
            return Err("Saved host store is unavailable".to_owned());
        };
        let function = js_sys::Reflect::get(&bridge, &JsValue::from_str("deleteAsync"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| "Saved host deletion is unavailable".to_owned())?;
        let value = function
            .call1(&bridge, &JsValue::from_str(host_id))
            .map_err(|_| "Could not start saved host deletion".to_owned())?;
        let promise = value
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| "Saved host deletion did not return a promise".to_owned())?;
        wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .map_err(|_| "IndexedDB failed to delete the saved host record".to_owned())?;
        Ok(())
    }

    pub fn load_offline_chats() -> OfflineChatCache {
        let Some(bridge) = chats_bridge() else {
            return OfflineChatCache::default();
        };
        let Some(function) = js_sys::Reflect::get(&bridge, &JsValue::from_str("snapshotJson"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
        else {
            return OfflineChatCache::default();
        };
        let Some(text) = function.call0(&bridge).ok().and_then(|v| v.as_string()) else {
            return OfflineChatCache::default();
        };
        let rows: Vec<BridgeChatRow> = match serde_json::from_str(&text) {
            Ok(rows) => rows,
            Err(e) => {
                log::warn!("[remote] ignoring unreadable offline chats snapshot: {e}");
                return OfflineChatCache::default();
            }
        };
        let mut cache = OfflineChatCache::default();
        for row in rows {
            let Ok(payload) = serde_json::from_str::<serde_json::Value>(&row.json) else {
                continue;
            };
            let chat = extract_offline_chat(&row.chat_id, &payload, row.accessed);
            cache.upsert(&row.host_id, chat);
        }
        cache
    }

    pub fn put_offline_chat_json(host_id: &str, chat_id: &str, payload_json: &str) {
        let Some(bridge) = chats_bridge() else {
            return;
        };
        let Ok(function) = js_sys::Reflect::get(&bridge, &JsValue::from_str("put"))
            .and_then(|v| v.dyn_into::<js_sys::Function>())
        else {
            return;
        };
        let _ = function.call3(
            &bridge,
            &JsValue::from_str(host_id),
            &JsValue::from_str(chat_id),
            &JsValue::from_str(payload_json),
        );
    }

    pub fn update_offline_chat_summary(
        host_id: &str,
        chat_id: &str,
        title: &str,
        updated_at: Option<u64>,
    ) {
        let Some(bridge) = chats_bridge() else {
            return;
        };
        let Ok(function) = js_sys::Reflect::get(&bridge, &JsValue::from_str("updateSummary"))
            .and_then(|v| v.dyn_into::<js_sys::Function>())
        else {
            return;
        };
        let args = js_sys::Array::new();
        args.push(&JsValue::from_str(host_id));
        args.push(&JsValue::from_str(chat_id));
        args.push(&JsValue::from_str(title));
        args.push(&updated_at.map_or(JsValue::NULL, |ts| JsValue::from_f64(ts as f64)));
        let _ = function.apply(&bridge, &args);
    }

    pub fn touch_offline_chat(host_id: &str, chat_id: &str) {
        let Some(bridge) = chats_bridge() else {
            return;
        };
        let Ok(function) = js_sys::Reflect::get(&bridge, &JsValue::from_str("touch"))
            .and_then(|v| v.dyn_into::<js_sys::Function>())
        else {
            return;
        };
        let _ = function.call2(&bridge, &JsValue::from_str(host_id), &JsValue::from_str(chat_id));
    }

    pub async fn delete_offline_host_async(host_id: &str) -> Result<(), String> {
        let Some(bridge) = chats_bridge() else {
            return Err("Offline chat cache store is unavailable".to_owned());
        };
        let function = js_sys::Reflect::get(&bridge, &JsValue::from_str("deleteHost"))
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or_else(|| "Offline chat cache deletion is unavailable".to_owned())?;
        let value = function
            .call1(&bridge, &JsValue::from_str(host_id))
            .map_err(|_| "Could not start offline chat cache deletion".to_owned())?;
        let promise = value
            .dyn_into::<js_sys::Promise>()
            .map_err(|_| "Offline chat cache deletion did not return a promise".to_owned())?;
        wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .map_err(|_| "IndexedDB failed to delete cached chats for this host".to_owned())?;
        Ok(())
    }

    pub fn clear_host_namespaced_storage_strict(host_id: &str) -> Result<(), String> {
        if host_id.is_empty() || host_id == LOCAL_HOST_ID {
            return Ok(());
        }
        let prefix = format!("troupe-host:{}:", ui::composer::encode_query(host_id));
        for storage in [local_storage(), session_storage()].into_iter().flatten() {
            let len = storage
                .length()
                .map_err(|_| "Could not read local browser storage for this host".to_owned())?;
            let mut to_remove = Vec::new();
            for index in 0..len {
                let key = storage
                    .key(index)
                    .map_err(|_| "Could not enumerate local browser storage for this host".to_owned())?;
                if let Some(key) = key
                    && key.starts_with(&prefix)
                {
                    to_remove.push(key);
                }
            }
            for key in to_remove {
                storage
                    .remove_item(&key)
                    .map_err(|_| "Could not clear local browser storage for this host".to_owned())?;
            }
        }
        if let Some(session) = session_storage() {
            let active = session
                .get_item(ACTIVE_HOST_KEY)
                .map_err(|_| "Could not read active host selection from session storage".to_owned())?;
            if active.as_deref() == Some(host_id) {
                session
                    .remove_item(ACTIVE_HOST_KEY)
                    .map_err(|_| "Could not clear active host selection from session storage".to_owned())?;
            }
        }
        Ok(())
    }

    pub fn page_host_id() -> Option<String> {
        session_storage()?.get_item(PAGE_HOST_KEY).ok().flatten().filter(|id| !id.is_empty())
    }

    pub fn note_page_host(host_id: &str) {
        if page_host_id().as_deref() != Some(host_id)
            && session_storage().is_some_and(|session| session.set_item(PAGE_HOST_KEY, host_id).is_err())
        {
            log::warn!("[remote] the page's own host could not be stored");
        }
    }

    pub fn restored_active_host_id() -> String {
        if let Some(window) = web_sys::window() {
            if let Ok(search) = window.location().search() {
                for part in search.trim_start_matches('?').split('&') {
                    if let Some((k, v)) = part.split_once('=')
                        && k == "troupeHostId"
                        && !v.is_empty()
                    {
                        return v.to_owned();
                    }
                }
            }
            if let Some(session) = session_storage()
                && let Ok(Some(id)) = session.get_item(ACTIVE_HOST_KEY)
                && !id.is_empty()
            {
                return id;
            }
        }
        LOCAL_HOST_ID.to_owned()
    }

    pub fn web_switch_host(host_id: &str) {
        let Some(window) = web_sys::window() else { return };
        let saved = session_storage().is_some_and(|session| {
            if host_id == LOCAL_HOST_ID {
                session.remove_item(ACTIVE_HOST_KEY).is_ok()
            } else {
                session.set_item(ACTIVE_HOST_KEY, host_id).is_ok()
            }
        });
        let location = window.location();
        if let Ok(href) = location.href()
            && let Some(next) = super::build_switch_url(&href, host_id, !saved)
        {
            if !saved || next != href {
                let _ = location.assign(&next);
                return;
            }
        }
        let _ = location.reload();
    }

    pub fn web_navigate(url: &str) {
        if let Some(window) = web_sys::window() {
            let _ = window.location().assign(url);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use store::install_dir;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use store::{chat_cache_dir, push_prefs_file};

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use store::override_file as override_test_file;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn config_dir() -> Option<std::path::PathBuf> {
    store::config_dir()
}

pub fn load() -> SavedHosts {
    store::load()
}

#[cfg(all(not(target_arch = "wasm32"), test))]
pub(crate) fn save(hosts: &SavedHosts) {
    store::save(hosts);
}

pub(crate) fn save_host(hosts: &SavedHosts, host: &SavedHost) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = host;
        store::save(hosts);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = hosts;
        store::save_host(host);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn try_save(hosts: &SavedHosts) -> Result<(), String> {
    store::try_save(hosts)
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn save_host_async(host: &SavedHost) -> Result<(), String> {
    if host.id.is_empty() || host.id == LOCAL_HOST_ID {
        return Ok(());
    }
    store::save_host_async(host).await
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn delete_host_async(host_id: &str) -> Result<(), String> {
    if host_id.is_empty() || host_id == LOCAL_HOST_ID {
        return Ok(());
    }
    store::delete_host_async(host_id).await
}

pub fn load_offline_chats() -> OfflineChatCache {
    store::load_offline_chats()
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn build_switch_url(href: &str, host_id: &str, fallback_query: bool) -> Option<String> {
    let mut parsed = url::Url::parse(href).ok()?;
    let mut pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "troupeHostId")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if fallback_query && host_id != LOCAL_HOST_ID {
        pairs.push(("troupeHostId".to_owned(), host_id.to_owned()));
    }
    if pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut serializer = parsed.query_pairs_mut();
        serializer.clear();
        for (k, v) in pairs {
            serializer.append_pair(&k, &v);
        }
    }
    Some(parsed.to_string())
}

pub(crate) fn resolve_web_base_url(
    origin: &str,
    active_host_id: &str,
    page_host_id: Option<&str>,
    hosts: &SavedHosts,
    page_protocol: Option<&str>,
    now_ms: u64,
) -> WebBaseUrlResolution {
    // The server this page came from is reached over the page's own origin. Its saved routes
    // (a relay, a tunnel) would be a detour to where the page already is.
    if active_host_id.is_empty() || active_host_id == LOCAL_HOST_ID || page_host_id == Some(active_host_id) {
        return WebBaseUrlResolution::Url(origin.to_owned());
    }
    let Some(host) = hosts.get(active_host_id, now_ms) else {
        return WebBaseUrlResolution::Url(origin.to_owned());
    };
    let https_page = page_protocol == Some("https:");
    let hint_url = host
        .network_hints
        .iter()
        .filter(|hint| !https_page || hint.route_url.starts_with("https://"))
        .max_by_key(|hint| hint.last_success_at)
        .map(|hint| hint.route_url.trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty());
    if let Some(url) = hint_url {
        return WebBaseUrlResolution::Url(url);
    }
    let pick = host
        .routes
        .iter()
        .filter(|route| !https_page || route.url.starts_with("https://"))
        .max_by_key(|route| route.last_seen_at)
        .map(|route| route.url.trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty());
    if let Some(url) = pick {
        return WebBaseUrlResolution::Url(url);
    }
    if https_page
        && (host.routes.iter().any(|route| route.url.starts_with("http://"))
            || host.network_hints.iter().any(|hint| hint.route_url.starts_with("http://")))
    {
        return WebBaseUrlResolution::BlockedMixedContent {
            host_id: host.id,
            reason: MIXED_CONTENT_ROUTE_REASON,
        };
    }
    WebBaseUrlResolution::Url(origin.to_owned())
}

/// The host that served this page, once a visit has learnt it. None outside a web page.
pub(crate) fn page_host_id() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    return store::page_host_id();
    #[cfg(not(target_arch = "wasm32"))]
    None
}

/// Keeps the id of the host that served this page, for the tab's next load.
pub(crate) fn note_page_host(host_id: &str) {
    #[cfg(target_arch = "wasm32")]
    store::note_page_host(host_id);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = host_id;
}

/// Resolve the base URL the web client should connect to at boot: the restored saved host
/// selected via the host switcher, or `BlockedMixedContent` when an `https:` page only has
/// insecure `http:` routes for that saved host.
pub fn resolve_web_launch_route(
    origin: &str,
    page_protocol: Option<&str>,
    now_ms: u64,
) -> WebBaseUrlResolution {
    let active_host_id = restored_active_host_id();
    let hosts = load();
    resolve_web_base_url(origin, &active_host_id, page_host_id().as_deref(), &hosts, page_protocol, now_ms)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn persist_offline_host_upserts(host_id: &str, chats: &[OfflineCachedChat]) {
    if host_id.is_empty() || host_id == LOCAL_HOST_ID || chats.is_empty() {
        return;
    }
    let saved = store::try_upsert_offline(|disk| {
        let mut changed = false;
        for chat in chats {
            changed |= disk.upsert(host_id, chat.clone());
        }
        changed
    });
    if let Err(e) = saved {
        log::warn!("[remote] {e}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn try_delete_offline_chats(host_id: &str, chat_ids: &[&String]) -> Result<(), String> {
    store::try_delete_offline(|disk| {
        let mut changed = false;
        for chat_id in chat_ids {
            changed |= disk.delete_chat(host_id, chat_id);
        }
        changed
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn try_delete_offline_host(host_id: &str) -> Result<(), String> {
    if host_id.is_empty() || host_id == LOCAL_HOST_ID {
        return Ok(());
    }
    store::try_delete_offline(|disk| disk.delete_host(host_id))
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn delete_offline_host_async(host_id: &str) -> Result<(), String> {
    if host_id.is_empty() || host_id == LOCAL_HOST_ID {
        return Ok(());
    }
    store::delete_offline_host_async(host_id).await
}

#[cfg(all(not(target_arch = "wasm32"), test))]
pub(crate) fn save_offline_chats(cache: &OfflineChatCache) {
    store::save_offline_chats(cache);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn try_clear_host_credential_storage(host_id: &str) -> Result<(), String> {
    if host_id.is_empty() || host_id == LOCAL_HOST_ID {
        return Ok(());
    }
    store::try_clear_credential(host_id)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn clear_host_namespaced_storage_strict(host_id: &str) -> Result<(), String> {
    store::clear_host_namespaced_storage_strict(host_id)
}

pub(crate) fn touch_offline_chat(host_id: &str, chat_id: &str) {
    #[cfg(target_arch = "wasm32")]
    store::touch_offline_chat(host_id, chat_id);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (host_id, chat_id);
}

pub(crate) fn restored_active_host_id() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        store::restored_active_host_id()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        LOCAL_HOST_ID.to_owned()
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_switch_host(host_id: &str) {
    store::web_switch_host(host_id);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_navigate(url: &str) {
    store::web_navigate(url);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn native_device_auth(pairing: Option<client::device::Pairing>) -> Option<client::DeviceAuth> {
    let dir = store::device_store_dir()?;
    let store = std::sync::Arc::new(client::device::native_file::FileDeviceStore::new(&dir));
    Some(match pairing {
        Some(pairing) => client::DeviceAuth::with_pairing(store, pairing),
        None => client::DeviceAuth::new(store),
    })
}

/// [`native_device_auth`] for a Troupe Connect relay pairing link (#2840 H3).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn native_relay_device_auth(pairing: client::device::Pairing) -> Option<client::DeviceAuth> {
    let dir = store::device_store_dir()?;
    let store = std::sync::Arc::new(client::device::native_file::FileDeviceStore::new(&dir));
    Some(client::DeviceAuth::with_relay_pairing(store, pairing))
}

/// The page protocol React's mixed-content rule keys on (`https:`), when there is one.
pub fn page_protocol() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()?.location().protocol().ok()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

impl State {
    /// Pin the host the authenticated reply names and remember the addresses it advertised.
    pub(crate) fn remote_authenticated(&mut self, reply: &client::ws::AuthenticatedReply) {
        let Some(identity) = &reply.host else { return };
        let now = crate::ids::now_ms() as u64;
        let advertised = reply.routes.as_deref().unwrap_or(&[]);
        match self.remote_hosts.upsert_host(identity, advertised, now) {
            Ok(host) => {
                let current = self
                    .remote_hosts
                    .record_route_success(&host.id, &self.session.server, self.session.remote_epoch.current(), now)
                    .unwrap_or(host);
                if !self.host_switcher.is_local_supervised
                    && (self.host_switcher.active_host_id == LOCAL_HOST_ID
                        || self.host_switcher.active_host_id == current.id)
                {
                    let was = std::mem::replace(&mut self.host_switcher.active_host_id, current.id.clone());
                    self.crew_host_named(&was, &current.id);
                }
                self.host_switcher.offline_reconnecting = false;
                self.host_switcher.blocked_route_reason = None;
                self.session.remote_host = Some(current.clone());
                self.save_live_host(&current);
            }
            Err(e) => {
                log::warn!("[remote] {e}");
                self.session.remote_host = None;
            }
        }
    }

    /// Saves what this link learned about `host`. The desktop writes the whole list, and a thread
    /// window's copy is as old as the window: it would bring a removed computer back and drop a
    /// new one. The main window's own link learns the same.
    fn save_live_host(&self, host: &SavedHost) {
        if cfg!(target_arch = "wasm32") || !matches!(self.route, crate::Route::ThreadWindow(_)) {
            save_host(&self.remote_hosts, host);
        }
    }

    /// Merge a host-level `routes.changed` event into the pinned host this link belongs to.
    pub(crate) fn remote_routes_changed(&mut self, event: &troupe_protocol::ws::WsEvent) {
        if event.kind != troupe_protocol::ws::WsEventType::RoutesChanged || event.sid.is_some() {
            return;
        }
        let Ok(changed) = serde_json::from_value::<RoutesChanged>(event.payload.clone()) else {
            log::warn!("[remote] unreadable routes.changed event");
            return;
        };
        let Some(host) = self.session.remote_host.as_ref().map(|host| host.id.clone()) else {
            return;
        };
        let now = crate::ids::now_ms() as u64;
        if let Some(updated) = self.remote_hosts.merge_routes(&host, &changed.routes, now) {
            self.session.remote_host = Some(updated.clone());
            self.save_live_host(&updated);
        }
    }

    /// The active host, when its chats are cached for offline reading.
    fn offline_host_id(&self) -> Option<String> {
        let host = self.session.remote_host.as_ref()?;
        (host.id != LOCAL_HOST_ID && !self.host_switcher.is_local_supervised).then(|| host.id.clone())
    }

    /// Cache the active remote host's chat summaries so they stay readable when offline. A crew
    /// member's chat is in no chat list, so it is not saved here either, and what was saved while
    /// an older host listed it as a quick chat goes.
    pub(crate) fn cache_listed_chats(&mut self) {
        let Some(host_id) = self.offline_host_id() else {
            return;
        };
        let crew: Vec<String> =
            self.session.chats.list().iter().filter(|c| c.is_crew()).map(|c| c.session_id.clone()).collect();
        self.forget_offline_chats(&host_id, &crew);
        #[cfg(not(target_arch = "wasm32"))]
        let mut updates = Vec::new();
        for chat in self.session.chats.list().iter().filter(|c| !c.is_crew() && !is_launch_placeholder(&c.session_id)) {
            let updated_at = (chat.last_activity_at.is_finite() && chat.last_activity_at > 0.0)
                .then_some(chat.last_activity_at as u64);
            let entry = OfflineCachedChat {
                chat_id: chat.session_id.clone(),
                title: chat.label().to_owned(),
                updated_at,
                preview: String::new(),
                messages: Vec::new(),
            };
            if self.offline_chats.upsert(&host_id, entry.clone()) {
                #[cfg(target_arch = "wasm32")]
                store::update_offline_chat_summary(
                    &host_id,
                    &entry.chat_id,
                    &entry.title,
                    entry.updated_at,
                );
                #[cfg(not(target_arch = "wasm32"))]
                updates.push(entry);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !updates.is_empty() {
            persist_offline_host_upserts(&host_id, &updates);
        }
    }

    /// Cache one complete loaded session payload under the active remote host for offline reading.
    /// A `slice` of the history (always one with `exhausted`) is never a full session snapshot and
    /// must not overwrite or shrink a cached full transcript. A crew member's chat is not saved,
    /// and an older copy of it goes, as in [`Self::cache_listed_chats`].
    pub(crate) fn cache_session_payload(
        &mut self,
        session_id: &str,
        payload: &serde_json::Value,
        slice: bool,
    ) {
        let Some(host_id) = self.offline_host_id() else {
            return;
        };
        if self.belongs_to_crew(session_id, payload.pointer("/metadata/crew")) {
            self.forget_offline_chats(&host_id, &[session_id.to_owned()]);
            return;
        }
        if slice || payload.get("exhausted").is_some_and(serde_json::Value::is_boolean) {
            return;
        }
        let now = crate::ids::now_ms() as u64;
        let cached = extract_offline_chat(session_id, payload, now);
        if self.offline_chats.upsert(&host_id, cached.clone()) {
            #[cfg(target_arch = "wasm32")]
            if let Ok(json) = serde_json::to_string(payload) {
                store::put_offline_chat_json(&host_id, session_id, &json);
            }
            #[cfg(not(target_arch = "wasm32"))]
            persist_offline_host_upserts(&host_id, &[cached]);
        }
    }

    /// Route racing turns on for a saved host this device can authenticate with (an enrolled
    /// device credential or an in-memory Troupe Connect grant) whenever multiple routes exist or
    /// any route uses an E2EE relay (`RouteKind::Relay`).
    pub(crate) fn route_race_config(&self, config: &client::Config) -> Option<client::raced_ws::RouteRaceConfig> {
        self.route_race_config_for(None, config)
    }

    pub(crate) fn route_race_config_for(
        &self,
        explicit_host_id: Option<&str>,
        config: &client::Config,
    ) -> Option<client::raced_ws::RouteRaceConfig> {
        let device = config.device.as_ref()?;
        let now = crate::ids::now_ms() as u64;
        let host = match explicit_host_id {
            Some(id) => self.remote_hosts.get(id, now)?,
            None => self.remote_hosts.find_by_url(&config.base_url, now)?,
        };
        let has_relay = host
            .routes
            .iter()
            .any(|r| r.kind == troupe_protocol::ws::RouteKind::Relay);
        if host.archived
            || !device.can_authenticate_route(&host.id)
            || (host.routes.len() < 2 && !has_relay)
        {
            return None;
        }
        // #2840 H3 / #2844 review: every saved route goes to the client, which
        // narrows each race to relay routes (and the relay factory, the only one
        // that may send the code) while a relay pairing code is unspent, and races
        // them all again once enrolled (`RacingWsClient::current_race_config`).
        let routes = host.routes.clone();
        let authenticate_payload: client::route_probe::AuthenticatePayload = std::sync::Arc::new(
            device.route_payload_factory(config.client_instance_id.clone(), config.device_id.clone()),
        );
        Some(client::raced_ws::RouteRaceConfig {
            host_id: host.id.clone(),
            public_spki: host.public_spki.clone(),
            routes,
            page_protocol: page_protocol(),
            last_successful_url: model::remote::last_successful_route_url(&host, self.session.remote_epoch.current()),
            authenticate_payload,
        })
    }
}

#[cfg(test)]
#[path = "remote_hosts_tests.rs"]
mod tests;

#[allow(dead_code)]
fn assert_routes_are_public_data(_: &[Route]) {}
