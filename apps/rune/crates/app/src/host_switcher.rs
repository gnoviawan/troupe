//! Host switcher state and actions: list saved hosts, switch active host without
//! killing host PTYs, rename locally, archive locally, remove with confirmation
//! (deleting only that host's record, cache and credential), reconnect an offline
//! host, and open Add a computer. The Remote popover renames, archives and removes
//! saved computers through the same actions.

use std::collections::BTreeMap;

use client::link::Status;
#[cfg(not(target_arch = "wasm32"))]
use model::remote::last_successful_route_url;
use model::remote::SavedHost;
use model::remote_cache::{
    LOCAL_HOST_ID, LOCAL_HOST_LABEL, OfflineCachedChat, format_relative_time_ms,
    parse_connect_host_url,
};
use model::remote_access;
use model::setup::AuthGate;
use rune::TextEdit;

use crate::host_switcher_writes::HostWriteKind;
#[cfg(target_arch = "wasm32")]
use crate::host_switcher_writes::HostWriteOutcome;
use crate::{State, remote_hosts};

/// Overlay key for the host switcher popover.
pub const KEY: &str = "host-switcher";
/// Overlay key for the remove-host confirmation dialog.
pub const REMOVE_CONFIRM: &str = "host-remove";
/// Anchor key for the phone drawer row trigger.
pub const DRAWER_TRIGGER_KEY: &str = "drawer-host-switcher";
/// Anchor key for the offline screen header trigger.
pub const OFFLINE_TRIGGER_KEY: &str = "offline-host-switcher";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostReachability {
    Online,
    Reconnecting,
    Offline,
    /// The computer refused this device's key for good (revoked, rejected, unknown): the key
    /// is gone and nothing retries until the user pairs again (#2983).
    NeedsPairing,
    Unknown,
}

impl HostReachability {
    /// The status word from the one vocabulary (#2840 spec section 5.2, React `statusMeta`).
    /// The route is never part of it; a saved host nothing has checked yet shows only when it was
    /// last seen.
    #[must_use]
    pub fn status_label(self, last_seen_at: Option<u64>, now_ms: u64) -> String {
        let seen = last_seen_at.map(|ts| format_relative_time_ms(ts, now_ms)).filter(|rel| !rel.is_empty());
        let last_seen = |rel: &str| remote_access::fill("devices.lastSeen", &[("rel", rel)]);
        match self {
            Self::Online => remote_access::Status::Online.word().to_owned(),
            Self::Reconnecting => remote_access::Status::Connecting.word().to_owned(),
            Self::Offline => {
                let word = remote_access::Status::Offline.word();
                seen.map_or_else(|| word.to_owned(), |rel| format!("{word} · {}", last_seen(&rel)))
            }
            Self::NeedsPairing => remote_access::Status::NeedsYou.word().to_owned(),
            Self::Unknown => seen.map_or_else(|| "Saved".to_owned(), |rel| last_seen(&rel)),
        }
    }

    /// The lamp beside the word (`docs/design/status.md`).
    #[must_use]
    pub fn lamp(self) -> remote_access::Lamp {
        match self {
            Self::Online => remote_access::Status::Online.lamp(),
            Self::Reconnecting => remote_access::Status::Connecting.lamp(),
            Self::NeedsPairing => remote_access::Status::NeedsYou.lamp(),
            Self::Offline | Self::Unknown => remote_access::Lamp::Muted,
        }
    }

    /// Online and connecting computers sort before offline ones (spec section 6).
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::Online | Self::Reconnecting => 0,
            Self::Offline | Self::NeedsPairing | Self::Unknown => 1,
        }
    }
}

/// The tag after a picker row's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostTag {
    /// The desktop's own row, once it has its one name.
    ThisComputer,
    /// The host serving this web page.
    ThisWindow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayHost {
    pub id: String,
    pub display_name: String,
    pub is_local: bool,
    pub archived: bool,
    pub last_seen_at: Option<u64>,
    pub status: HostReachability,
    pub tag: Option<HostTag>,
    /// End-to-end encrypted only: a lock after the name (spec section 6).
    pub e2ee_only: bool,
}

pub struct HostSwitcherUi {
    pub active_host_id: String,
    pub is_desktop: bool,
    pub is_local_supervised: bool,
    pub device_auth: Option<client::DeviceAuth>,
    pub anchor: String,
    pub renaming_id: Option<String>,
    pub rename_input: TextEdit,
    pub rename_error: Option<String>,
    /// Popover-level action alert (React's `actionError`), e.g. archive failures.
    pub action_error: Option<String>,
    pub pending_remove: Option<SavedHost>,
    pub remove_error: Option<String>,
    pub removing: bool,
    pub blocked_route_reason: Option<String>,
    pub selected_offline_chat: Option<String>,
    pub offline_reconnecting: bool,
    /// The active host halted with `DEVICE_AUTH_UNAVAILABLE` while this device held no key,
    /// grant or pairing code for it: a host with one route lands there once a carrier dropped
    /// a refused key, and only pairing again helps (#2983 review).
    pub key_missing: bool,
    pub host_statuses: BTreeMap<String, HostReachability>,
    pub now_override: Option<u64>,
    /// When the open picker re-reads the Troupe Connect fleet next (app clock).
    pub fleet_refresh_at: Option<f64>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) removal_inbox:
        std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<Result<String, String>>>>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) write_inbox:
        std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<HostWriteOutcome>>>,
    #[cfg(test)]
    pub(crate) switched_hosts: Vec<String>,
    #[cfg(test)]
    pub(crate) connect_targets: Vec<String>,
    /// Hosts a pasted relay pairing link saved (#2840 H3).
    #[cfg(test)]
    pub(crate) relay_pairing_hosts: Vec<String>,
    #[cfg(test)]
    pub(crate) reconnect_requests: Vec<String>,
}

impl Default for HostSwitcherUi {
    fn default() -> Self {
        Self {
            active_host_id: remote_hosts::restored_active_host_id(),
            is_desktop: !cfg!(target_arch = "wasm32"),
            is_local_supervised: false,
            device_auth: None,
            anchor: DRAWER_TRIGGER_KEY.to_owned(),
            renaming_id: None,
            rename_input: TextEdit::default(),
            rename_error: None,
            action_error: None,
            pending_remove: None,
            remove_error: None,
            removing: false,
            blocked_route_reason: None,
            selected_offline_chat: None,
            offline_reconnecting: false,
            key_missing: false,
            host_statuses: BTreeMap::new(),
            now_override: None,
            fleet_refresh_at: None,
            #[cfg(target_arch = "wasm32")]
            removal_inbox: std::rc::Rc::new(std::cell::RefCell::new(
                std::collections::VecDeque::new(),
            )),
            #[cfg(target_arch = "wasm32")]
            write_inbox: std::rc::Rc::new(std::cell::RefCell::new(
                std::collections::VecDeque::new(),
            )),
            #[cfg(test)]
            switched_hosts: Vec::new(),
            #[cfg(test)]
            connect_targets: Vec::new(),
            #[cfg(test)]
            relay_pairing_hosts: Vec::new(),
            #[cfg(test)]
            reconnect_requests: Vec::new(),
        }
    }
}

pub(crate) fn current_origin_label(server: &str) -> String {
    if let Ok(parsed) = url::Url::parse(server)
        && let Some(host) = parsed.host_str()
    {
        return match parsed.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        };
    }
    "Current server".to_owned()
}

/// The `/ws` halt when this device could not sign the host's challenge.
pub(crate) const DEVICE_AUTH_UNAVAILABLE: &str = "DEVICE_AUTH_UNAVAILABLE";

/// A halt code that means the computer will never accept this device's key again.
#[must_use]
pub(crate) fn needs_pairing(code: &str) -> bool {
    use client::device::{RefusalKind, device_refusal_kind};
    matches!(device_refusal_kind(code), Some(RefusalKind::Revoked | RefusalKind::Rejected | RefusalKind::RePair))
}

impl State {
    /// True when the active saved computer refused this device's key and waits for Pair again.
    #[must_use]
    pub fn active_host_needs_pairing(&self) -> bool {
        self.host_switcher.active_host_id != LOCAL_HOST_ID
            && matches!(&self.session.status, Status::Halted { code, .. } if self.halt_needs_pairing(code))
    }

    /// A halt of the active host's link that only pairing again recovers from.
    #[must_use]
    pub(crate) fn halt_needs_pairing(&self, code: &str) -> bool {
        needs_pairing(code) || (code == DEVICE_AUTH_UNAVAILABLE && self.host_switcher.key_missing)
    }

    /// Whether this device holds nothing for `host_id` that could answer its challenge.
    pub(crate) fn device_lacks_key(&self, host_id: &str) -> bool {
        let device = self.host_switcher.device_auth.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let device = device.or_else(|| remote_hosts::native_device_auth(None));
        device.is_some_and(|device| !device.can_authenticate_route(host_id))
    }

    pub(crate) fn host_switcher_now_ms(&self) -> u64 {
        self.host_switcher
            .now_override
            .unwrap_or_else(|| crate::ids::now_ms() as u64)
    }

    pub(crate) fn resolve_host_reachability(&self, host_id: &str, is_local: bool) -> HostReachability {
        if let Some(status) = self.host_switcher.host_statuses.get(host_id) {
            return *status;
        }
        if is_local && self.host_switcher.is_desktop {
            return HostReachability::Online;
        }
        if host_id == self.host_switcher.active_host_id {
            if self.host_switcher.blocked_route_reason.is_some() {
                return HostReachability::Offline;
            }
            if self.session.status == Status::Live {
                return HostReachability::Online;
            }
            if self.first_run.auth == AuthGate::NetworkError && !self.host_switcher.offline_reconnecting {
                return HostReachability::Offline;
            }
            return match self.session.status {
                Status::Live => HostReachability::Online,
                Status::Connecting | Status::Reconnecting { .. } => HostReachability::Reconnecting,
                Status::Halted { ref code, .. } if self.halt_needs_pairing(code) => HostReachability::NeedsPairing,
                Status::Halted { .. } | Status::Stopped | Status::HostOffline => {
                    HostReachability::Offline
                }
            };
        }
        // Troupe Connect knows whether the account's computers are online.
        if let Some(fleet) = self.troupe_connect.model.fleet_hosts.iter().find(|h| h.host_id == host_id) {
            return if fleet.online { HostReachability::Online } else { HostReachability::Offline };
        }
        HostReachability::Unknown
    }

    /// This desktop computer's own host id (its Troupe Connect link status), or `None` in a
    /// browser, which has no "This computer" row. Seeded at launch from the managed server's
    /// `/health`; without a seed, the local host's link status while it is shown.
    pub(crate) fn this_desktop_host_id(&self) -> Option<String> {
        if !self.host_switcher.is_desktop {
            return None;
        }
        if let Some(id) = &self.troupe_connect.orig_local_host_id {
            return Some(id.clone());
        }
        if self.host_switcher.active_host_id != LOCAL_HOST_ID {
            return None;
        }
        self.troupe_connect.model.host_status.as_ref().map(|h| h.host_id.clone())
    }

    #[must_use]
    pub fn active_display_host(&self) -> Option<DisplayHost> {
        let (visible, archived) = self.host_switcher_display_hosts();
        let active_id = self.host_switcher.active_host_id.as_str();
        visible
            .iter()
            .chain(archived.iter())
            .find(|host| host.id == active_id)
            .cloned()
            .or_else(|| visible.into_iter().next())
    }

    #[must_use]
    pub fn active_host_label(&self) -> String {
        self.active_display_host()
            .map(|host| host.display_name)
            .unwrap_or_else(|| {
                if self.host_switcher.is_desktop {
                    LOCAL_HOST_LABEL.to_owned()
                } else {
                    current_origin_label(&self.session.server)
                }
            })
    }

    /// True when the active saved remote host is offline or retrying after a failed connect,
    /// so its cached chats should be offered for offline reading.
    #[must_use]
    pub(crate) fn active_host_offline_readable(&self) -> bool {
        let active_id = self.host_switcher.active_host_id.as_str();
        if active_id == LOCAL_HOST_ID || self.session.status == Status::Live {
            return false;
        }
        let reachability = self.resolve_host_reachability(active_id, false);
        self.host_switcher.blocked_route_reason.is_some()
            || reachability == HostReachability::Offline
            || reachability == HostReachability::NeedsPairing
            || (reachability == HostReachability::Reconnecting
                && (self.host_switcher.offline_reconnecting
                    || (!self.session.projects.store.is_loaded
                        && matches!(self.session.status, Status::Reconnecting { .. }))))
            || self.first_run.auth == AuthGate::NetworkError
    }

    /// True when the full-page offline fallback screen should replace the workspace.
    #[must_use]
    pub fn is_offline_host_screen(&self) -> bool {
        (!self.session.projects.store.is_loaded && self.active_host_offline_readable())
            || self.active_host_needs_pairing()
    }

    #[must_use]
    pub fn offline_host_reconnecting(&self) -> bool {
        if self.host_switcher.blocked_route_reason.is_some() {
            return false;
        }
        matches!(self.session.status, Status::Connecting | Status::Reconnecting { .. })
            || self.resolve_host_reachability(&self.host_switcher.active_host_id, false)
                == HostReachability::Reconnecting
    }

    #[must_use]
    pub fn active_offline_chats(&self) -> Vec<OfflineCachedChat> {
        let Some(host) = self.active_display_host() else {
            return Vec::new();
        };
        if host.is_local {
            return Vec::new();
        }
        self.offline_chats.list_host(&host.id)
    }

    pub fn toggle_host_switcher(&mut self, anchor: &str) {
        if self.overlays.is_open(KEY) && self.host_switcher.anchor == anchor {
            self.close(KEY);
            return;
        }
        self.host_switcher.anchor = anchor.to_owned();
        self.overlays.open(KEY);
        self.host_switcher_opened();
    }

    pub(crate) fn host_switcher_closed(&mut self) {
        self.host_switcher.fleet_refresh_at = None;
        self.host_switcher.renaming_id = None;
        self.host_switcher.rename_error = None;
        self.host_switcher.action_error = None;
        self.host_switcher.selected_offline_chat = None;
    }

    pub(crate) fn host_remove_closed(&mut self) {
        self.host_switcher.pending_remove = None;
        self.host_switcher.remove_error = None;
        self.host_switcher.removing = false;
    }

    /// Switch the client to `host_id` (Rune's equivalent of React's `switchHost`).
    /// Never kills host PTYs: dropping/reloading client sockets detaches cleanly.
    pub fn switch_host(&mut self, host_id: &str) {
        if host_id.is_empty() {
            return;
        }
        if host_id == self.host_switcher.active_host_id {
            let status = self.resolve_host_reachability(host_id, host_id == LOCAL_HOST_ID);
            if status != HostReachability::Offline {
                self.close(KEY);
            }
            return;
        }
        let target = host_id.to_owned();
        self.close(KEY);
        log::info!("[host-switcher] switching active host to {target}");
        #[cfg(test)]
        self.host_switcher.switched_hosts.push(target.clone());

        #[cfg(target_arch = "wasm32")]
        {
            self.host_switcher.active_host_id = target.clone();
            self.host_switcher.selected_offline_chat = None;
            remote_hosts::web_switch_host(&target);
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(wake) = self.waker.clone() {
                let target_config = self.config_for_host(&target);
                let is_local_supervised = target == LOCAL_HOST_ID
                    && target_config.as_ref().is_some_and(|c| c.host_local.is_some());
                crate::reload_for_host(self, wake, target, is_local_supervised, target_config);
                return;
            }
            let now = self.host_switcher_now_ms();
            self.host_switcher.active_host_id = target.clone();
            self.host_switcher.is_local_supervised = target == LOCAL_HOST_ID;
            self.host_switcher.selected_offline_chat = None;
            if target == LOCAL_HOST_ID {
                self.session.remote_host = None;
                self.session.server = crate::LAUNCH
                    .get()
                    .and_then(|l| l.config.as_ref().map(|c| c.base_url.clone()))
                    .unwrap_or_default();
            } else if let Some(saved) = self.remote_hosts.get(&target, now) {
                self.session.server = self.preferred_route_url(&saved).unwrap_or_default();
                self.session.remote_host = Some(saved);
            } else {
                self.session.remote_host = None;
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn preferred_route_url(&self, host: &SavedHost) -> Option<String> {
        last_successful_route_url(host, self.session.remote_epoch.current())
            .or_else(|| host.routes.first().map(|route| route.url.clone()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn config_for_host(&self, host_id: &str) -> Option<client::Config> {
        if host_id == LOCAL_HOST_ID {
            return crate::LAUNCH.get().and_then(|launch| launch.config.clone());
        }
        let now = self.host_switcher_now_ms();
        let saved = self.remote_hosts.get(host_id, now)?;
        let base_url = self.preferred_route_url(&saved)?;
        let device = self
            .host_switcher
            .device_auth
            .clone()
            .or_else(|| remote_hosts::native_device_auth(None));
        // The account's keys can hold more than these: the grant of a computer that has just let
        // this device in, and the key it then got there.
        let granted = self.troupe_connect.remote_device_auth.clone();
        let able = |keys: &client::DeviceAuth| keys.can_authenticate_route(host_id);
        let device = device.clone().filter(able).or_else(|| granted.filter(able)).or(device);
        Some(client::Config {
            base_url,
            token: None,
            device_id: self.session.device_id.clone(),
            client_instance_id: format!("rune-{}", crate::ids::uuid()),
            seed: crate::seed(),
            // This config signs device challenges for this saved host only (`client::host_pin`):
            // a route's server cannot relay another host's challenge.
            expected_host_id: Some(saved.id.clone()),
            host_local: None,
            device,
        })
    }

    pub fn start_rename_host(&mut self, host_id: &str) {
        if host_id == LOCAL_HOST_ID {
            return;
        }
        let now = self.host_switcher_now_ms();
        let Some(host) = self.remote_hosts.get(host_id, now) else {
            return;
        };
        self.host_switcher.renaming_id = Some(host.id);
        // The name's field takes the keyboard as it appears, from the menu item or button pressed.
        self.host_switcher.rename_input = TextEdit::new(&host.display_name);
        self.host_switcher.rename_input.focused = true;
        self.host_switcher.rename_error = None;
        self.host_switcher.action_error = None;
    }

    pub fn cancel_rename_host(&mut self) {
        self.host_switcher.renaming_id = None;
        self.host_switcher.rename_error = None;
    }

    pub fn save_rename_host(&mut self) {
        let Some(host_id) = self.host_switcher.renaming_id.clone() else {
            return;
        };
        let trimmed = self.host_switcher.rename_input.text.trim().to_owned();
        if trimmed.is_empty() {
            self.host_switcher.rename_error = Some("Enter a host name.".to_owned());
            return;
        }
        let now = self.host_switcher_now_ms();
        // Prepare the record on a snapshot so a durable failure leaves the saved
        // name untouched; React awaits `backend.put` before adopting a rename.
        let mut pending = self.remote_hosts.clone();
        let Some(updated) = pending.rename_host(&host_id, &trimmed, now) else {
            self.host_switcher.rename_error = Some("Could not rename this host.".to_owned());
            return;
        };
        self.persist_host_write(HostWriteKind::Rename, host_id, pending, updated);
    }

    pub fn toggle_archive_host(&mut self, host_id: &str) {
        // React clears `actionError` when an archive starts (`handleToggleArchive`),
        // so a stale failure never stays visible while the new write is pending.
        self.host_switcher.action_error = None;
        if host_id == LOCAL_HOST_ID {
            return;
        }
        let now = self.host_switcher_now_ms();
        let Some(existing) = self.remote_hosts.get(host_id, now) else {
            return;
        };
        let mut pending = self.remote_hosts.clone();
        let Some(updated) = pending.set_archived(host_id, !existing.archived, now) else {
            return;
        };
        self.persist_host_write(HostWriteKind::Archive, host_id.to_owned(), pending, updated);
    }

    pub fn request_remove_host(&mut self, host_id: &str) {
        if host_id == LOCAL_HOST_ID {
            return;
        }
        let now = self.host_switcher_now_ms();
        let Some(host) = self.remote_hosts.get(host_id, now) else {
            return;
        };
        self.host_switcher.pending_remove = Some(host);
        self.host_switcher.remove_error = None;
        self.host_switcher.removing = false;
        self.overlays.open(REMOVE_CONFIRM);
    }

    pub fn cancel_remove_host(&mut self) {
        if self.host_switcher.removing {
            return;
        }
        self.close(REMOVE_CONFIRM);
    }

    /// Delete only the pending host's cached chats (summaries and payload files),
    /// device credential, namespaced storage and push prefs, and finally its
    /// saved-host record (record LAST, matching React's `removeSavedHostData`).
    /// Never closes as success or switches away until every durable delete commits.
    pub fn confirm_remove_host(&mut self) {
        if self.host_switcher.removing {
            return;
        }
        let Some(target) = self.host_switcher.pending_remove.clone() else {
            self.close(REMOVE_CONFIRM);
            return;
        };
        if target.id.is_empty() || target.id == LOCAL_HOST_ID {
            self.close(REMOVE_CONFIRM);
            return;
        }
        self.host_switcher.remove_error = None;

        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Err(err) = remote_hosts::try_delete_offline_host(&target.id) {
                log::warn!("[host-switcher] failed to delete cached chats for {}: {err}", target.id);
                self.host_switcher.remove_error = Some(
                    "Could not remove cached chats for this host. The host was kept so you can try again."
                        .to_owned(),
                );
                return;
            }
            if let Err(err) = self.push.chat_cache.delete_host(&target.id) {
                log::warn!(
                    "[host-switcher] failed to delete cached chat payloads for {}: {err}",
                    target.id
                );
                self.host_switcher.remove_error = Some(
                    "Could not remove cached chats for this host. The host was kept so you can try again."
                        .to_owned(),
                );
                return;
            }

            if let Some(device_auth) = &self.host_switcher.device_auth
                && let Err(err) = device_auth.try_clear_host(&target.id)
            {
                log::warn!(
                    "[host-switcher] failed to clear device credential for {}: {err}",
                    target.id
                );
                self.host_switcher.remove_error = Some(
                    "Could not remove the device credential for this host. The host was kept so you can try again."
                        .to_owned(),
                );
                return;
            }
            if let Err(err) = remote_hosts::try_clear_host_credential_storage(&target.id) {
                log::warn!(
                    "[host-switcher] failed to clear host credential storage for {}: {err}",
                    target.id
                );
                self.host_switcher.remove_error = Some(
                    "Could not remove the device credential for this host. The host was kept so you can try again."
                        .to_owned(),
                );
                return;
            }
            if let Err(err) =
                crate::push_storage::clear_host_push_prefs(&*self.push.store, &target.id)
            {
                log::warn!(
                    "[host-switcher] failed to clear push preferences for {}: {err}",
                    target.id
                );
                self.host_switcher.remove_error = Some(
                    "Could not clear local data for this host. The host was kept so you can try again."
                        .to_owned(),
                );
                return;
            }

            let mut next_hosts = self.remote_hosts.clone();
            next_hosts.remove_host(&target.id);
            if let Err(err) = remote_hosts::try_save(&next_hosts) {
                log::warn!(
                    "[host-switcher] failed to delete saved host record for {}: {err}",
                    target.id
                );
                self.host_switcher.remove_error =
                    Some("Could not delete the saved host record. Try again.".to_owned());
                return;
            }

            crate::thread_window::native::end_host(&target.id);
            self.remote_hosts = next_hosts;
            self.offline_chats.delete_host(&target.id);
            self.finish_host_removal(&target.id);
        }

        #[cfg(target_arch = "wasm32")]
        {
            self.host_switcher.removing = true;
            let host_id = target.id;
            let inbox = self.host_switcher.removal_inbox.clone();
            let waker = self.waker.clone();
            let push_store = std::sync::Arc::clone(&self.push.store);
            wasm_bindgen_futures::spawn_local(async move {
                let outcome = async {
                    remote_hosts::delete_offline_host_async(&host_id).await.map_err(|err| {
                        log::warn!("[host-switcher] failed to delete cached chats for {host_id}: {err}");
                        "Could not remove cached chats for this host. The host was kept so you can try again."
                            .to_owned()
                    })?;
                    client::browser_device::clear_async(&host_id).await.map_err(|err| {
                        log::warn!("[host-switcher] failed to clear device credential for {host_id}: {err}");
                        "Could not remove the device credential for this host. The host was kept so you can try again."
                            .to_owned()
                    })?;
                    remote_hosts::clear_host_namespaced_storage_strict(&host_id).map_err(|err| {
                        log::warn!("[host-switcher] failed to clear browser storage for {host_id}: {err}");
                        "Could not clear local browser storage for this host. The host was kept so you can try again."
                            .to_owned()
                    })?;
                    crate::push_storage::clear_host_push_prefs(&*push_store, &host_id).map_err(|err| {
                        log::warn!("[host-switcher] failed to clear push preferences for {host_id}: {err}");
                        "Could not clear local browser storage for this host. The host was kept so you can try again."
                            .to_owned()
                    })?;
                    remote_hosts::delete_host_async(&host_id).await.map_err(|err| {
                        log::warn!("[host-switcher] failed to delete saved host record for {host_id}: {err}");
                        "Could not delete the saved host record. Try again.".to_owned()
                    })?;
                    Ok::<String, String>(host_id)
                }
                .await;
                inbox.borrow_mut().push_back(outcome);
                if let Some(wake) = waker {
                    wake();
                }
            });
        }
    }

    /// Drain asynchronous browser host-removal completions after all durable
    /// deletes commit, plus durable saved-host writes (rename/archive) that
    /// landed in `write_inbox`.
    pub(crate) fn host_switcher_tick(&mut self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            let outcomes: Vec<Result<String, String>> =
                self.host_switcher.removal_inbox.borrow_mut().drain(..).collect();
            let wrote = self.drain_host_writes();
            if outcomes.is_empty() && !wrote {
                return false;
            }
            for outcome in outcomes {
                match outcome {
                    Ok(host_id) => {
                        self.offline_chats.delete_host(&host_id);
                        self.remote_hosts.remove_host(&host_id);
                        self.finish_host_removal(&host_id);
                    }
                    Err(message) => {
                        self.host_switcher.removing = false;
                        self.host_switcher.remove_error = Some(message);
                    }
                }
            }
            true
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            false
        }
    }

    pub(crate) fn finish_host_removal(&mut self, host_id: &str) {
        self.drop_parked(host_id);
        // The key is off the disk. The account and every computer's state can still hold a copy.
        let states = self.fleet.parked.values().map(|parked| &**parked).chain([&*self]);
        let copies = states.flat_map(|s| {
            [s.host_switcher.device_auth.as_ref(), s.first_run.config.as_ref().and_then(|c| c.device.as_ref())]
        });
        for keys in copies.chain([self.troupe_connect.remote_device_auth.as_ref()]).flatten() {
            keys.clear_host_memory(host_id);
        }
        self.host_switcher.removing = false;
        self.host_switcher.remove_error = None;
        self.host_switcher.pending_remove = None;
        self.close(REMOVE_CONFIRM);

        if self.session.remote_host.as_ref().is_some_and(|h| h.id == host_id) {
            self.session.remote_host = None;
        }
        self.host_switcher.host_statuses.remove(host_id);
        self.host_switcher.selected_offline_chat = None;
        if host_id == self.host_switcher.active_host_id {
            self.host_switcher.blocked_route_reason = None;
        }
        log::info!("[host-switcher] removed saved host {host_id} and its local cache");

        if host_id == self.host_switcher.active_host_id {
            let remaining = self.remote_hosts.hosts();
            let next_id = if self.host_switcher.is_desktop {
                LOCAL_HOST_ID.to_owned()
            } else {
                remaining
                    .iter()
                    .find(|h| !h.archived)
                    .or_else(|| remaining.first())
                    .map(|h| h.id.clone())
                    .unwrap_or_else(|| LOCAL_HOST_ID.to_owned())
            };
            self.switch_host(&next_id);
            // Switching away parked the removed host; it must not keep its links.
            self.drop_parked(host_id);
        }
    }

    /// Add a computer: the picker closes and the steps' sheet opens on `tab` (Pair again asks
    /// for a link).
    pub fn host_switcher_add_computer(&mut self, tab: crate::add_computer::Tab) {
        self.host_switcher.action_error = None;
        self.close(KEY);
        log::info!("[host-switcher] opens Add a computer ({tab:?})");
        self.overlays.open(crate::remote_access_popover::ADD_COMPUTER);
        self.add_computer_show(tab);
    }

    /// Open a pasted host or pairing link (Add a computer's I have a link): a relay
    /// pairing link pairs through Troupe Connect, any other link connects to its address. The
    /// error to show when the link is not one.
    pub(crate) fn open_connect_link(&mut self, raw: &str) -> Result<(), String> {
        let Some(parsed) = parse_connect_host_url(raw) else {
            return Err("Enter a valid http:// or https:// host or pairing link.".to_owned());
        };
        // #2840 H3: a relay pairing link pairs through Troupe Connect, not the link's address.
        let relay = crate::relay_pairing::relay_pairing_from_link(&parsed)?;
        // #2844 review: the link's relay must be a Connect server this app trusts.
        if let Some(Err(message)) = relay.as_ref().map(|r| self.check_relay_pairing_origin(r)) {
            return Err(message);
        }
        self.close(KEY);
        log::info!("[host-switcher] opening pairing/connect link");
        self.open_parsed_connect_link(parsed, relay);
        Ok(())
    }

    fn open_parsed_connect_link(&mut self, parsed: String, relay: Option<crate::relay_pairing::RelayPairing>) {
        #[cfg(test)]
        self.host_switcher.connect_targets.push(parsed.clone());

        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(relay) = relay {
                self.open_relay_pairing(relay);
                return;
            }
        }
        // The web client hands a relay link to the hosted web app, which pairs it.
        #[cfg(target_arch = "wasm32")]
        let _ = relay;

        #[cfg(target_arch = "wasm32")]
        {
            remote_hosts::web_navigate(&parsed);
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let Ok(mut url) = url::Url::parse(&parsed) else { return };
            let pairing = url
                .fragment()
                .and_then(|frag| client::device::pairing_from_fragment(frag).ok().flatten());
            let paired_host_id = pairing.as_ref().map(|p| p.host_id.clone());
            let target_host_id = paired_host_id.clone().unwrap_or_else(|| LOCAL_HOST_ID.to_owned());
            url.set_fragment(None);
            let base_url = url.as_str().trim_end_matches('/').to_owned();
            if let Some(wake) = self.waker.clone() {
                let device = remote_hosts::native_device_auth(pairing)
                    .or_else(|| self.host_switcher.device_auth.clone());
                let config = client::Config {
                    base_url,
                    token: None,
                    device_id: self.session.device_id.clone(),
                    client_instance_id: format!("rune-{}", crate::ids::uuid()),
                    seed: crate::seed(),
                    expected_host_id: paired_host_id,
                    host_local: None,
                    device,
                };
                // A new link for this host replaces any parked one.
                self.drop_parked(&target_host_id);
                crate::reload_for_host(self, wake, target_host_id, false, Some(config));
            }
        }
    }

    pub(crate) fn host_switcher_status_changed(&mut self, status: &Status) {
        self.host_switcher.key_missing = matches!(status, Status::Halted { code, .. } if code == DEVICE_AUTH_UNAVAILABLE)
            && self.host_switcher.active_host_id != LOCAL_HOST_ID
            && self.device_lacks_key(&self.host_switcher.active_host_id.clone());
        if matches!(
            status,
            Status::Live | Status::Stopped | Status::Halted { .. } | Status::HostOffline
        ) {
            self.host_switcher.offline_reconnecting = false;
            self.host_switcher
                .host_statuses
                .remove(&self.host_switcher.active_host_id);
        }
        // When leaving the offline page, close a switcher still anchored to the offline trigger
        // so Rune does not keep an invisible modal input scope for an unmounted anchor.
        if matches!(status, Status::Live)
            && self.overlays.is_open(KEY)
            && self.host_switcher.anchor == OFFLINE_TRIGGER_KEY
        {
            self.close(KEY);
        }
    }

    /// Pair again after the computer refused this device's key, which is already dropped. A
    /// computer on the signed-in Troupe Connect account gets a fresh enrollment grant for a new
    /// key. Any other needs a new pairing link from that computer, so Add a computer opens on
    /// I have a link: reconnecting has nothing left to sign with.
    pub fn pair_again_host(&mut self, host_id: &str) {
        let in_fleet = self.troupe_connect.model.session.is_some()
            && self.troupe_connect.model.fleet_hosts.iter().any(|h| h.host_id == host_id);
        if in_fleet {
            log::info!("[host-switcher] pairing again with host {host_id} through Troupe Connect");
            self.troupe_connect_switch_to_host(host_id);
            return;
        }
        log::info!("[host-switcher] host {host_id} is not on a Connect account; asking for a pairing link");
        self.host_switcher_add_computer(crate::add_computer::Tab::Link);
    }

    pub fn reconnect_host(&mut self, host_id: &str) {
        if self.host_switcher.blocked_route_reason.is_some() {
            let now = self.host_switcher_now_ms();
            let has_secure_route = self.remote_hosts.get(host_id, now).is_some_and(|host| {
                host.routes.iter().any(|r| r.url.starts_with("https://"))
                    || host.network_hints.iter().any(|h| h.route_url.starts_with("https://"))
            });
            if !has_secure_route {
                log::warn!(
                    "[host-switcher] skipping reconnect for {host_id}: {}",
                    self.host_switcher.blocked_route_reason.as_deref().unwrap_or("")
                );
                self.host_switcher.offline_reconnecting = false;
                return;
            }
            self.host_switcher.blocked_route_reason = None;
        }
        log::info!("[host-switcher] retrying connection for host {host_id}");
        #[cfg(test)]
        self.host_switcher.reconnect_requests.push(host_id.to_owned());
        self.host_switcher.offline_reconnecting = true;
        // Derive active host state from `self.session.status` instead of pinning an override
        // so terminal failures re-enable retry and a live link returns to Online.
        self.host_switcher.host_statuses.remove(host_id);
        self.session.status = Status::Reconnecting { tries: 1, delay_s: 0.0 };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(wake) = self.waker.clone()
            && let Some(config) = self.config_for_host(host_id)
        {
            self.host_switcher.device_auth = config.device.clone();
            // By the host asked for: saved hosts can share a route URL, so a lookup by URL
            // could race another host's routes.
            let race = self.route_race_config_for(Some(host_id), &config);
            #[cfg(test)]
            {
                self.session.race_host = race.as_ref().map(|r| r.host_id.clone());
            }
            self.session.terms.host = Some(crate::term_host::TermHost::connect(config.clone(), wake.clone()));
            self.connect(crate::Host::connect_with_race(config, wake, race));
        }
        #[cfg(target_arch = "wasm32")]
        {
            // Reconnect the socket directly without reopening the boot splash gate,
            // keeping the offline screen visible while the retry runs.
            self.first_run.connected_config = None;
            self.first_run_connect();
        }
    }

    pub fn open_offline_chat(&mut self, chat_id: &str) {
        self.host_switcher.selected_offline_chat = Some(chat_id.to_owned());
        let host_id = self.host_switcher.active_host_id.clone();
        if host_id != LOCAL_HOST_ID {
            self.offline_chats.touch(&host_id, chat_id);
            remote_hosts::touch_offline_chat(&host_id, chat_id);
        }
    }

    pub fn close_offline_chat(&mut self) {
        self.host_switcher.selected_offline_chat = None;
    }
}
