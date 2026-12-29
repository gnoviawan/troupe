//! The host picker's rows (#2840 spec section 6; React `HostSwitcher.tsx`): this computer
//! once, under its one name with a **This computer** tag (desktop) or the page's host with a
//! **This window** tag (web); then online A–Z, then offline A–Z; status words from the one
//! vocabulary, a lock for end-to-end encrypted only. A saved copy of this computer is dropped
//! from the view and deleted from saved hosts. The open picker re-reads the fleet every 30 s.

use model::remote::saved_host_last_seen_at;
use model::remote_cache::{LOCAL_HOST_ID, LOCAL_HOST_LABEL};

use crate::State;
use crate::host_switcher::{DisplayHost, HostTag, current_origin_label};

/// How often an open picker re-reads the Troupe Connect fleet.
pub const FLEET_REFRESH_SECS: f64 = 30.0;

/// Picker order: online A–Z, then offline A–Z (`sortPickerHosts`). The local row stays first.
pub fn sort_picker_hosts(hosts: &mut [DisplayHost]) {
    hosts.sort_by(|a, b| {
        a.status
            .rank()
            .cmp(&b.status.rank())
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
    });
}

impl State {
    /// This computer's Connect host id as the picker sees it: the desktop's own, or on the web the
    /// host serving the page while it is the active one.
    pub(crate) fn picker_this_host_id(&self) -> Option<String> {
        if self.host_switcher.is_desktop {
            return self.this_desktop_host_id();
        }
        if self.host_switcher.active_host_id != LOCAL_HOST_ID {
            return None;
        }
        self.troupe_connect.model.host_status.as_ref().map(|h| h.host_id.clone()).filter(|id| !id.is_empty())
    }

    /// Visible and archived picker rows.
    #[must_use]
    pub fn host_switcher_display_hosts(&self) -> (Vec<DisplayHost>, Vec<DisplayHost>) {
        let mut local = Vec::new();
        let mut visible = Vec::new();
        let mut archived = Vec::new();
        let desktop = self.host_switcher.is_desktop;
        let status = self.troupe_connect.model.host_status.as_ref();
        let this_name = status.map(|h| h.display_name.trim().to_owned()).filter(|n| !n.is_empty());
        let this_e2ee = status.is_some_and(|h| h.e2ee_only);

        if desktop {
            local.push(DisplayHost {
                id: LOCAL_HOST_ID.to_owned(),
                display_name: this_name.clone().unwrap_or_else(|| LOCAL_HOST_LABEL.to_owned()),
                is_local: true,
                archived: false,
                last_seen_at: None,
                status: self.resolve_host_reachability(LOCAL_HOST_ID, true),
                tag: this_name.as_ref().map(|_| HostTag::ThisComputer),
                e2ee_only: this_e2ee,
            });
        } else if self.host_switcher.active_host_id == LOCAL_HOST_ID {
            local.push(DisplayHost {
                id: LOCAL_HOST_ID.to_owned(),
                display_name: this_name.clone().unwrap_or_else(|| current_origin_label(&self.session.server)),
                is_local: true,
                archived: false,
                last_seen_at: None,
                status: self.resolve_host_reachability(LOCAL_HOST_ID, false),
                tag: Some(HostTag::ThisWindow),
                e2ee_only: this_e2ee,
            });
        }

        let this_host_id = self.picker_this_host_id();
        for host in self.remote_hosts.hosts() {
            // This PC is listed once: a saved copy of its own Connect record would route it to
            // itself through the relay (#2840). On the web it is the page's host, already listed.
            if !local.is_empty() && this_host_id.as_deref() == Some(host.id.as_str()) {
                continue;
            }
            let fleet = self.troupe_connect.model.fleet_hosts.iter().find(|f| f.host_id == host.id);
            let saved_seen = saved_host_last_seen_at(&host);
            let last_seen_at = match fleet {
                Some(f) if f.last_seen_at_ms > 0 => Some(saved_seen.unwrap_or(0).max(f.last_seen_at_ms)),
                _ => saved_seen,
            };
            let item = DisplayHost {
                id: host.id.clone(),
                display_name: host.display_name.clone(),
                is_local: false,
                archived: host.archived,
                last_seen_at,
                status: self.resolve_host_reachability(&host.id, false),
                tag: None,
                e2ee_only: fleet.is_some_and(|f| f.e2ee_only),
            };
            if host.archived {
                archived.push(item);
            } else {
                visible.push(item);
            }
        }
        sort_picker_hosts(&mut visible);
        local.extend(visible);
        (local, archived)
    }

    /// The picker opened: drop saved copies of this computer and read the fleet.
    pub(crate) fn host_switcher_opened(&mut self) {
        self.host_switcher_drop_saved_self();
        self.host_switcher.fleet_refresh_at = Some(self.now);
    }

    /// Delete saved copies of this computer (spec section 6, D11), so they stop routing this PC to
    /// itself. Desktop only; the web's page host is a real saved host elsewhere.
    /// The browser build has no desktop row, so nothing to drop there.
    pub(crate) fn host_switcher_drop_saved_self(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.host_switcher.is_desktop {
                return;
            }
            let Some(id) = self.this_desktop_host_id() else { return };
            if !self.remote_hosts.hosts().iter().any(|h| h.id == id) {
                return;
            }
            let mut next = self.remote_hosts.clone();
            next.remove_host(&id);
            if let Err(err) = crate::remote_hosts::try_save(&next) {
                log::warn!("[host-switcher] could not drop saved host {id}: {err}");
                return;
            }
            self.remote_hosts = next;
            log::info!("[host-switcher] dropped saved host {id}: it is this computer");
        }
    }

    /// While the picker or the Remote popover is open, re-read the fleet now and every 30 s, so a
    /// stopped computer turns Offline. The next wake time, if any.
    pub(crate) fn host_switcher_fleet_tick(&mut self, now: f64) -> Option<f64> {
        if !self.overlays.is_open(crate::host_switcher::KEY) && !self.remote_popover.open && !self.switch_lists_computers() {
            self.host_switcher.fleet_refresh_at = None;
            return None;
        }
        let at = *self.host_switcher.fleet_refresh_at.get_or_insert(now);
        if now < at {
            return Some(at);
        }
        if self.troupe_connect.model.session.is_some() && self.troupe_connect.oauth_poll.is_none() {
            self.troupe_connect_refresh();
        }
        let next = now + FLEET_REFRESH_SECS;
        self.host_switcher.fleet_refresh_at = Some(next);
        Some(next)
    }
}
