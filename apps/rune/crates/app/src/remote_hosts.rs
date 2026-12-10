//! Saved remote-host persistence and host-context updates.
//!
//! The record holds public host identity and addresses only. Device credential
//! material belongs to the credential unit's store; nothing here reads or writes it.

use model::remote::SavedHosts;
use troupe_protocol::ws::{Route, RoutesChanged};

use crate::State;

#[cfg(target_arch = "wasm32")]
const STORAGE_KEY: &str = "troupe.remoteHosts.v1";

#[cfg(not(target_arch = "wasm32"))]
mod store {
    #[cfg(test)]
    use std::cell::RefCell;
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
        static TEST_FILE: RefCell<Option<PathBuf>> = RefCell::new(None);
    }

    /// The desktop entry points the store at its config dir before the app state is built.
    pub fn install_dir(dir: &Path) {
        let _ = DIR.set(dir.to_path_buf());
    }

    fn file() -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(file) = TEST_FILE.with(|slot| slot.borrow().clone()) {
            return Some(file);
        }
        DIR.get().map(|dir| dir.join("remote").join("client.json"))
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
}

#[cfg(target_arch = "wasm32")]
mod store {
    use super::*;

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    pub fn load() -> SavedHosts {
        let Some(text) = storage().and_then(|storage| storage.get_item(STORAGE_KEY).ok().flatten()) else {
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
        if let Some(storage) = storage()
            && storage.set_item(STORAGE_KEY, &text).is_err()
        {
            log::warn!("[remote] could not write saved hosts to browser storage");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use store::install_dir;

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use store::override_file as override_test_file;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn config_dir() -> Option<std::path::PathBuf> {
    store::config_dir()
}

pub fn load() -> SavedHosts {
    store::load()
}

pub(crate) fn save(hosts: &SavedHosts) {
    store::save(hosts);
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
