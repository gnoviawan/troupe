//! Opening {name}: what Your computers shows after Open, while the computer connects and loads
//! (build contract 2026-12-18, mockup `Phone.dc.html`; React `OpeningScreen.tsx`). The steps
//! follow the link: reached, allowed, loading. A device the computer has not allowed yet shows
//! the code to check there. The view is `opening_view.rs`.

use client::link::Status;
use model::device_trust::ThisDeviceGate;
use model::remote_cache::{LOCAL_HOST_ID, OfflineCachedChat};
use model::setup::AuthGate;

use crate::State;

/// The name this client enrolls with (`client::device`'s authenticate payload), which the
/// computer's approval box shows.
pub(crate) const THIS_DEVICE: &str = "Rune";

/// Cached chats the screen lists while the computer loads.
const CACHED_CHATS_SHOWN: usize = 3;

/// Where opening a computer stands (React `OpeningPhase`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OpeningPhase {
    Reaching,
    Waiting { code: Option<String> },
    Loading,
}

#[must_use]
pub(crate) fn opening_phase(status: &Status, gate: &ThisDeviceGate) -> OpeningPhase {
    if let ThisDeviceGate::Waiting { approval_code, .. } = gate {
        return OpeningPhase::Waiting { code: approval_code.clone() };
    }
    // The link is live only once the computer accepted this device.
    if *status == Status::Live { OpeningPhase::Loading } else { OpeningPhase::Reaching }
}

impl State {
    /// The computer Open was pressed on, while it is the one connecting and nothing else
    /// (offline, refused, turned off) has taken the screen.
    pub(crate) fn opening_host(&self) -> Option<&str> {
        let id = self.home.opening.as_deref()?;
        let targeted = self.first_run.config.as_ref().and_then(|c| c.expected_host_id.as_deref()) == Some(id);
        let blocked = matches!(self.first_run.auth, AuthGate::Unauthorized | AuthGate::PolicyOff)
            || !matches!(self.device_trust.gate, ThisDeviceGate::None | ThisDeviceGate::Waiting { .. })
            || self.is_offline_host_screen();
        (targeted && !blocked && !self.session.projects.store.is_loaded).then_some(id)
    }

    /// The computer's name: its saved record, else the account's record, else its id.
    pub(crate) fn opening_name(&self, host_id: &str) -> String {
        let now_ms = self.host_switcher_now_ms();
        self.remote_hosts
            .get(host_id, now_ms)
            .map(|h| h.display_name)
            .or_else(|| {
                let fleet = &self.troupe_connect.model.fleet_hosts;
                fleet.iter().find(|h| h.host_id == host_id).map(|h| h.display_name.clone())
            })
            .unwrap_or_else(|| host_id.to_owned())
    }

    /// The newest chats this client already has for the computer.
    pub(crate) fn opening_cached_chats(&self, host_id: &str) -> Vec<OfflineCachedChat> {
        let mut chats = self.offline_chats.list_host(host_id);
        chats.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        chats.truncate(CACHED_CHATS_SHOWN);
        chats
    }

    /// Back to your computers: leave the computer for the list (React `switchHost('local')`).
    pub(crate) fn opening_back(&mut self) {
        log::info!("[opening] back to Your computers");
        self.home.opening = None;
        #[cfg(target_arch = "wasm32")]
        crate::remote_hosts::web_switch_host(LOCAL_HOST_ID);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(wake) = self.waker.clone() {
            let config = self.config_for_host(LOCAL_HOST_ID);
            let supervised = config.as_ref().is_some_and(|c| c.host_local.is_some());
            crate::reload_for_host(self, wake, LOCAL_HOST_ID.to_owned(), supervised, config);
        }
    }
}
