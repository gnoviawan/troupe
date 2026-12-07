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
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};

    use super::*;

    static DIR: OnceLock<PathBuf> = OnceLock::new();
    static TEST_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

    /// The desktop entry points the store at its config dir before the app state is built.
    pub fn install_dir(dir: &Path) {
        let _ = DIR.set(dir.to_path_buf());
    }

    fn file() -> Option<PathBuf> {
        if let Some(file) = TEST_FILE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return Some(file);
        }
        DIR.get().map(|dir| dir.join("remote").join("client.json"))
    }

    #[cfg(test)]
    pub fn override_file(file: Option<PathBuf>) {
        *TEST_FILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = file;
    }

    pub fn load() -> SavedHosts {
        let Some(file) = file() else { return SavedHosts::default() };
        if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
            log::warn!("[remote] refusing symlinked saved-host file {}", file.display());
            return SavedHosts::default();
        }
        let data = match fs::read(&file) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SavedHosts::default(),
            Err(e) => {
                log::warn!("[remote] could not read {}: {e}", file.display());
                return SavedHosts::default();
            }
        };
        match serde_json::from_slice(&data) {
            Ok(hosts) => hosts,
            Err(e) => {
                log::warn!("[remote] ignoring unreadable saved hosts in {}: {e}", file.display());
                SavedHosts::default()
            }
        }
    }

    pub fn save(hosts: &SavedHosts) {
        let Some(file) = file() else { return };
        let Some(dir) = file.parent() else { return };
        if let Err(e) = fs::create_dir_all(dir) {
            log::warn!("[remote] could not create {}: {e}", dir.display());
            return;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Err(e) = fs::set_permissions(dir, fs::Permissions::from_mode(0o700)) {
                log::warn!("[remote] could not protect {}: {e}", dir.display());
            }
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = dir.join(format!(".client-{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut created = false;
        let write = (|| -> std::io::Result<()> {
            if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(std::io::Error::other("saved-host target is a symlink"));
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
            out.write_all(&serde_json::to_vec(hosts).map_err(|e| std::io::Error::other(e.to_string()))?)?;
            out.sync_all()?;
            fs::rename(&tmp, &file)?;
            #[cfg(unix)]
            fs::File::open(dir)?.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write {
            log::warn!("[remote] could not write {}: {e}", file.display());
            if created { let _ = fs::remove_file(&tmp); }
        }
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

pub fn load() -> SavedHosts {
    store::load()
}

pub(crate) fn save(hosts: &SavedHosts) {
    store::save(hosts);
}

/// The page protocol React's mixed-content rule keys on (`https:`), when there is one.
#[cfg(target_arch = "wasm32")]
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

    /// Route racing stays off while the link's only credential is the shared bearer token.
    /// Unit d5b owns device-credential route auth; this seam deliberately returns no race
    /// rather than copying that token onto an alternate address.
    pub(crate) fn route_race_config(&self, _config: &client::Config) -> Option<client::raced_ws::RouteRaceConfig> {
        None
    }
}

#[cfg(test)]
#[path = "remote_hosts_tests.rs"]
mod tests;

#[allow(dead_code)]
fn assert_routes_are_public_data(_: &[Route]) {}
