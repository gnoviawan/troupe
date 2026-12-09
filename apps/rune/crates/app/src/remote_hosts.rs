//! Saved remote-host persistence, per-host offline chat cache, and host-context updates.
//!
//! The saved-host record holds public host identity and addresses only. Device
//! credential material belongs to `client::device`; removal clears only the
//! target host's credential and local cache, never another host's.

use model::remote::SavedHosts;
use model::remote_cache::{LOCAL_HOST_ID, OfflineCachedChat, OfflineChatCache, extract_offline_chat};
use troupe_protocol::ws::{Route, RoutesChanged};

use crate::State;

#[cfg(target_arch = "wasm32")]
const STORAGE_KEY: &str = "troupe.remoteHosts.v1";
#[cfg(target_arch = "wasm32")]
const OFFLINE_CHATS_KEY: &str = "troupe.offlineChats.v1";
#[cfg(target_arch = "wasm32")]
const ACTIVE_HOST_KEY: &str = "troupe.activeHostId";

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

    pub fn load() -> SavedHosts {
        let Some(file) = file() else { return SavedHosts::default() };
        client::device::native_file::load_hosts(&file)
    }

    pub fn save(hosts: &SavedHosts) {
        let Some(file) = file() else { return };
        client::device::native_file::save_hosts(&file, hosts);
    }

    pub fn load_offline_chats() -> OfflineChatCache {
        let Some(file) = offline_chats_file() else {
            return OfflineChatCache::default();
        };
        if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
            log::warn!("[remote] refusing symlinked offline chat cache {}", file.display());
            return OfflineChatCache::default();
        }
        let data = match fs::read(&file) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return OfflineChatCache::default(),
            Err(e) => {
                log::warn!("[remote] could not read {}: {e}", file.display());
                return OfflineChatCache::default();
            }
        };
        match serde_json::from_slice::<OfflineChatCache>(&data) {
            Ok(cache) => cache,
            Err(e) => {
                log::warn!("[remote] ignoring unreadable offline chat cache {}: {e}", file.display());
                OfflineChatCache::default()
            }
        }
    }

    pub fn save_offline_chats(cache: &OfflineChatCache) {
        let Some(file) = offline_chats_file() else { return };
        let Some(dir) = file.parent() else { return };
        if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
            log::warn!("[remote] refusing to overwrite symlinked offline chat cache {}", file.display());
            return;
        }
        let Ok(bytes) = serde_json::to_vec(cache) else { return };
        if let Err(e) = fs::create_dir_all(dir) {
            log::warn!("[remote] could not create {}: {e}", dir.display());
            return;
        }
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
            fs::rename(&tmp, &file)?;
            Ok(())
        })();
        if let Err(e) = write {
            let _ = fs::remove_file(&tmp);
            log::warn!("[remote] could not write {}: {e}", file.display());
        }
    }

    pub fn clear_credential(host_id: &str) {
        let Some(file) = file() else { return };
        client::device::native_file::clear_credential(&file, host_id);
    }

    pub fn device_store_dir() -> Option<PathBuf> {
        DIR.get().cloned()
    }
}

#[cfg(target_arch = "wasm32")]
mod store {
    use super::*;

    fn local_storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    fn session_storage() -> Option<web_sys::Storage> {
        web_sys::window()?.session_storage().ok().flatten()
    }

    pub fn load() -> SavedHosts {
        let Some(text) = local_storage().and_then(|storage| storage.get_item(STORAGE_KEY).ok().flatten()) else {
            return SavedHosts::default();
        };
        match serde_json::from_str(&text) {
            Ok(hosts) => hosts,
            Err(e) => {
                log::warn!("[remote] ignoring unreadable saved hosts in browser storage: {e}");
                SavedHosts::default()
            }
        }
    }

    pub fn save(hosts: &SavedHosts) {
        let Ok(text) = serde_json::to_string(hosts) else { return };
        if let Some(storage) = local_storage()
            && storage.set_item(STORAGE_KEY, &text).is_err()
        {
            log::warn!("[remote] could not write saved hosts to browser storage");
        }
    }

    pub fn load_offline_chats() -> OfflineChatCache {
        let Some(text) = local_storage().and_then(|storage| storage.get_item(OFFLINE_CHATS_KEY).ok().flatten()) else {
            return OfflineChatCache::default();
        };
        match serde_json::from_str(&text) {
            Ok(cache) => cache,
            Err(e) => {
                log::warn!("[remote] ignoring unreadable offline chats in browser storage: {e}");
                OfflineChatCache::default()
            }
        }
    }

    pub fn save_offline_chats(cache: &OfflineChatCache) {
        let Ok(text) = serde_json::to_string(cache) else { return };
        if let Some(storage) = local_storage()
            && storage.set_item(OFFLINE_CHATS_KEY, &text).is_err()
        {
            log::warn!("[remote] could not write offline chats to browser storage");
        }
    }

    pub fn clear_credential(host_id: &str) {
        let prefix = format!("troupe-host:{}:", ui::composer::encode_query(host_id));
        for storage in [local_storage(), session_storage()].into_iter().flatten() {
            let Ok(len) = storage.length() else { continue };
            let mut to_remove = Vec::new();
            for index in 0..len {
                if let Ok(Some(key)) = storage.key(index)
                    && key.starts_with(&prefix)
                {
                    to_remove.push(key);
                }
            }
            for key in to_remove {
                let _ = storage.remove_item(&key);
            }
        }
        if let Some(session) = session_storage()
            && session.get_item(ACTIVE_HOST_KEY).ok().flatten().as_deref() == Some(host_id)
        {
            let _ = session.remove_item(ACTIVE_HOST_KEY);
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

pub fn load() -> SavedHosts {
    store::load()
}

pub(crate) fn save(hosts: &SavedHosts) {
    store::save(hosts);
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
    hosts: &SavedHosts,
    page_protocol: Option<&str>,
    now_ms: u64,
) -> String {
    if active_host_id.is_empty() || active_host_id == LOCAL_HOST_ID {
        return origin.to_owned();
    }
    let Some(host) = hosts.get(active_host_id, now_ms) else {
        return origin.to_owned();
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
        return url;
    }
    let pick = host
        .routes
        .iter()
        .filter(|route| !https_page || route.url.starts_with("https://"))
        .max_by_key(|route| route.last_seen_at)
        .or_else(|| host.routes.first());
    pick.map(|route| route.url.trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| origin.to_owned())
}

/// Resolve the base URL the web client should connect to at boot: the restored saved host
/// selected via the host switcher, or the page's own origin when no remote host is active.
pub fn resolve_web_launch_base_url(origin: &str, page_protocol: Option<&str>, now_ms: u64) -> String {
    let active_host_id = restored_active_host_id();
    let hosts = load();
    resolve_web_base_url(origin, &active_host_id, &hosts, page_protocol, now_ms)
}

pub(crate) fn persist_offline_host_upserts(host_id: &str, chats: &[OfflineCachedChat]) {
    if host_id.is_empty() || host_id == LOCAL_HOST_ID || chats.is_empty() {
        return;
    }
    let mut disk = load_offline_chats();
    let mut changed = false;
    for chat in chats {
        if disk.upsert(host_id, chat.clone()) {
            changed = true;
        }
    }
    if changed {
        save_offline_chats(&disk);
    }
}

pub(crate) fn persist_offline_host_delete(host_id: &str) {
    if host_id.is_empty() || host_id == LOCAL_HOST_ID {
        return;
    }
    let mut disk = load_offline_chats();
    if disk.delete_host(host_id) {
        save_offline_chats(&disk);
    }
}

pub(crate) fn save_offline_chats(cache: &OfflineChatCache) {
    store::save_offline_chats(cache);
}

pub(crate) fn clear_host_credential_storage(host_id: &str) {
    store::clear_credential(host_id);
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
                    .record_route_success(&host.id, &self.server, self.remote_epoch.current(), now)
                    .unwrap_or(host);
                if !self.host_switcher.is_local_supervised
                    && (self.host_switcher.active_host_id == LOCAL_HOST_ID
                        || self.host_switcher.active_host_id == current.id)
                {
                    self.host_switcher.active_host_id = current.id.clone();
                }
                self.host_switcher.offline_reconnecting = false;
                self.remote_host = Some(current);
                save(&self.remote_hosts);
            }
            Err(e) => {
                log::warn!("[remote] {e}");
                self.remote_host = None;
            }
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
        let Some(host) = self.remote_host.as_ref().map(|host| host.id.clone()) else {
            return;
        };
        let now = crate::ids::now_ms() as u64;
        if self.remote_hosts.merge_routes(&host, &changed.routes, now).is_some() {
            self.remote_host = self.remote_hosts.get(&host, now);
            save(&self.remote_hosts);
        }
    }

    /// Cache the active remote host's chat summaries so they stay readable when offline.
    pub(crate) fn cache_listed_chats(&mut self) {
        let Some(host_id) = self.remote_host.as_ref().map(|host| host.id.clone()) else {
            return;
        };
        if host_id == LOCAL_HOST_ID || self.host_switcher.is_local_supervised {
            return;
        }
        let mut updates = Vec::new();
        for chat in &self.chats.list {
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
                updates.push(entry);
            }
        }
        if !updates.is_empty() {
            persist_offline_host_upserts(&host_id, &updates);
        }
    }

    /// Cache one loaded session payload under the active remote host for offline reading.
    pub(crate) fn cache_session_payload(&mut self, session_id: &str, payload: &serde_json::Value) {
        let Some(host_id) = self.remote_host.as_ref().map(|host| host.id.clone()) else {
            return;
        };
        if host_id == LOCAL_HOST_ID || self.host_switcher.is_local_supervised {
            return;
        }
        let now = crate::ids::now_ms() as u64;
        let cached = extract_offline_chat(session_id, payload, now);
        if self.offline_chats.upsert(&host_id, cached.clone()) {
            persist_offline_host_upserts(&host_id, &[cached]);
        }
    }

    /// Route racing turns on only for a saved host this device has already enrolled with.
    /// The probe factory captures the device-credential layer, never the shared bearer token.
    pub(crate) fn route_race_config(&self, config: &client::Config) -> Option<client::raced_ws::RouteRaceConfig> {
        let device = config.device.as_ref()?;
        let now = crate::ids::now_ms() as u64;
        let host = self.remote_hosts.find_by_url(&config.base_url, now)?;
        if host.archived || host.routes.len() < 2 || !device.restore(&host.id) {
            return None;
        }
        Some(client::raced_ws::RouteRaceConfig {
            host_id: host.id.clone(),
            public_spki: host.public_spki.clone(),
            routes: host.routes.clone(),
            page_protocol: page_protocol(),
            last_successful_url: model::remote::last_successful_route_url(&host, self.remote_epoch.current()),
            authenticate_payload: std::sync::Arc::new(device.route_payload_factory(
                config.client_instance_id.clone(),
                config.device_id.clone(),
            )),
        })
    }
}

#[cfg(test)]
#[path = "remote_hosts_tests.rs"]
mod tests;

#[allow(dead_code)]
fn assert_routes_are_public_data(_: &[Route]) {}
