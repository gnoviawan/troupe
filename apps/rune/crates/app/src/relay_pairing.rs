//! Pairing without GitHub over the Troupe Connect relay (#2840 H3), Rune side.
//!
//! A host that pairs over the relay hands out
//! `{app}/pair#pair=…&host=…&key=…&spki=…&relay=…` (the host id stays in the
//! fragment; `/pair` is a path no app route claims). Pasted into the native
//! host switcher, Rune saves a host it has not saved yet with its pinned key
//! and a manual `relay` route, then switches to it with the pairing code in
//! memory. The route race takes the relay route (the only one the code may
//! ride, see `route_race_config_for` and `DeviceAuth::relay_route_payload_factory`),
//! runs the E2EE handshake pinned to `spki`, and redeems the code inside the
//! encrypted channel. Rune on the web hands the link to the hosted web app
//! instead, which does the same.
//!
//! #2844 review: a link never adds or changes routes on a host Rune already
//! saved (that host is only selected, unarchived if needed, and its own relay
//! route carries the code), and its relay must be this app's Troupe Connect
//! server or the signed-in session's issuer.

use client::device::Pairing;
use model::remote::normalize_route_url;

use crate::State;

/// Copy shown when a relay pairing link is malformed or its key does not match.
pub(crate) const INVALID_RELAY_LINK: &str =
    "This pairing link is damaged. Ask for a new pairing code on the other computer.";

/// Copy shown when a relay pairing link names a relay this app does not use.
pub(crate) const UNTRUSTED_RELAY_LINK: &str =
    "This pairing link uses a Troupe Connect server this app does not trust. Ask for a new pairing code on the other computer.";

/// Toast shown when a link names a host this device saved without a relay route:
/// the link never adds one (#2844 review), so the code has no route to ride.
pub(crate) const NO_RELAY_ROUTE_TITLE: &str = "This computer has no Troupe Connect route";
pub(crate) const NO_RELAY_ROUTE_DETAIL: &str = "Remove it and open the link again.";

/// Toast shown when the new host from a relay link could not be saved.
pub(crate) const SAVE_FAILED_TITLE: &str = "Couldn't save this computer";
pub(crate) const SAVE_FAILED_DETAIL: &str = "Check that Troupe can write its settings, then open the link again.";

/// A parsed relay pairing link.
#[derive(Clone, Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) struct RelayPairing {
    pub pairing: Pairing,
    pub public_spki: String,
    /// The Connect origin that relays to the host.
    pub relay_url: String,
}

/// The relay pairing in `link`, `Ok(None)` for any other link, or the copy to
/// show when it is a relay link that cannot be trusted.
pub(crate) fn relay_pairing_from_link(link: &str) -> Result<Option<RelayPairing>, String> {
    let Ok(url) = url::Url::parse(link) else {
        return Ok(None);
    };
    let Some(fragment) = url.fragment() else {
        return Ok(None);
    };
    let has_relay_fields = fragment
        .split('&')
        .any(|part| part.starts_with("relay=") || part.starts_with("spki="));
    let Some(pairing) = client::device::pairing_from_fragment(fragment)
        .ok()
        .flatten()
    else {
        return if has_relay_fields {
            Err(INVALID_RELAY_LINK.to_owned())
        } else {
            Ok(None)
        };
    };
    if !has_relay_fields {
        return Ok(None);
    }
    let Some(link) = client::device::relay_link::from_fragment(fragment, &pairing) else {
        return Err(INVALID_RELAY_LINK.to_owned());
    };
    let relay_url = normalize_route_url(&link.relay)
        .filter(|url| url.starts_with("https://") || is_loopback(url))
        .ok_or_else(|| INVALID_RELAY_LINK.to_owned())?;
    Ok(Some(RelayPairing {
        pairing,
        public_spki: link.public_spki,
        relay_url,
    }))
}

fn is_loopback(url: &str) -> bool {
    ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|prefix| url == *prefix || url.starts_with(&format!("{prefix}:")))
}

impl State {
    /// The Connect origins a relay pairing link may name: the one configured in
    /// settings (the built-in server by default) and the signed-in session's
    /// issuer. The built-in server is not trusted on its own once another
    /// server is configured (#2844 review).
    pub(crate) fn trusted_relay_pairing_origins(&self) -> Vec<String> {
        let connect = &self.troupe_connect.model;
        [
            Some(connect.connect_url.as_str()),
            connect.session.as_ref().map(|s| s.connect_url.as_str()),
        ]
        .into_iter()
        .flatten()
        .filter_map(crate::relay_auth::strict_connect_issuer_origin)
        .collect()
    }

    /// `Err` with the copy to show when `relay`'s Connect origin is not trusted.
    pub(crate) fn check_relay_pairing_origin(&self, relay: &RelayPairing) -> Result<(), String> {
        let origin = crate::relay_auth::route_origin(&relay.relay_url);
        if origin.is_some_and(|o| self.trusted_relay_pairing_origins().contains(&o)) {
            return Ok(());
        }
        log::warn!(
            "[relay-pairing] refusing link for host {}: its relay is not a trusted Troupe Connect server",
            relay.pairing.host_id
        );
        Err(UNTRUSTED_RELAY_LINK.to_owned())
    }

    /// Open a relay pairing link: save a NEW host with its key and relay route,
    /// or only select a host already saved, then switch with the code in memory.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn open_relay_pairing(&mut self, relay: RelayPairing) {
        if self.check_relay_pairing_origin(&relay).is_err() {
            return;
        }
        let now = crate::ids::now_ms() as u64;
        let host_id = relay.pairing.host_id.clone();
        let saved = match self.remote_hosts.get(&host_id, now) {
            Some(existing) => match self.select_existing_relay_pairing_host(existing, &relay, now) {
                Some(saved) => saved,
                None => return,
            },
            None => match self.save_new_relay_pairing_host(&relay, now) {
                Some(saved) => saved,
                None => return,
            },
        };
        let has_relay_route = saved
            .routes
            .iter()
            .any(|route| route.kind == troupe_protocol::ws::RouteKind::Relay);
        if !has_relay_route {
            log::warn!("[relay-pairing] saved host {host_id} has no relay route; the link cannot pair it");
        }
        #[cfg(test)]
        self.host_switcher.relay_pairing_hosts.push(host_id.clone());

        #[cfg(not(target_arch = "wasm32"))]
        {
            let base_url = saved
                .routes
                .iter()
                .find(|route| route.kind == troupe_protocol::ws::RouteKind::Relay)
                .and_then(|route| model::remote::route_endpoint_base(route, &host_id));
            match (self.waker.clone(), base_url) {
                (Some(wake), Some(base_url)) => {
                    let device = crate::remote_hosts::native_relay_device_auth(relay.pairing);
                    let config = client::Config {
                        base_url,
                        token: None,
                        device_id: self.session.device_id.clone(),
                        client_instance_id: format!("rune-{}", crate::ids::uuid()),
                        seed: crate::seed(),
                        expected_host_id: Some(host_id.clone()),
                        host_local: None,
                        device,
                    };
                    // A new link for this host replaces any parked one.
                    self.drop_parked(&host_id);
                    crate::reload_for_host(self, wake, host_id, false, Some(config));
                }
                // An already saved host without a relay route: select it as it
                // is. `switch_host` replaces the state, so the toast comes after.
                (Some(_), None) => self.switch_host(&host_id),
                (None, _) => {}
            }
        }
        // #2844 review: shown after the switch, which replaces the state (and
        // its toasts) through `reload_for_host`.
        if !has_relay_route {
            self.toast_error(NO_RELAY_ROUTE_TITLE, NO_RELAY_ROUTE_DETAIL);
        }
    }

    /// A host this device already saved: never add or change its routes or key
    /// from a link. Unarchive it so the route race (not a plain socket) runs.
    fn select_existing_relay_pairing_host(
        &mut self,
        existing: model::remote::SavedHost,
        relay: &RelayPairing,
        now: u64,
    ) -> Option<model::remote::SavedHost> {
        let host_id = existing.id.clone();
        if existing.public_spki != relay.public_spki {
            log::warn!("[relay-pairing] not pairing with {host_id}: the link's key differs from the saved one");
            self.toast_error(
                "This computer's key changed",
                "Remove it from your computers, then use a new pairing link.",
            );
            return None;
        }
        let saved = if existing.archived {
            let restored = self.remote_hosts.set_archived(&host_id, false, now)?;
            crate::remote_hosts::save_host(&self.remote_hosts, &restored);
            log::info!("[relay-pairing] unarchived saved host {host_id} for its pairing link");
            restored
        } else {
            existing
        };
        log::info!("[relay-pairing] link for already saved host {host_id}: selecting it, routes unchanged");
        Some(saved)
    }

    fn save_new_relay_pairing_host(
        &mut self,
        relay: &RelayPairing,
        now: u64,
    ) -> Option<model::remote::SavedHost> {
        let host_id = relay.pairing.host_id.clone();
        let identity = troupe_protocol::ws::AuthHost {
            id: host_id.clone(),
            display_name: "Troupe computer".to_owned(),
            public_spki: relay.public_spki.clone(),
            generation: 1,
        };
        if let Err(err) = self.remote_hosts.upsert_host(&identity, &[], now) {
            log::warn!("[relay-pairing] not pairing with {host_id}: {err}");
            self.toast_error(
                "This computer's key changed",
                "Remove it from your computers, then use a new pairing link.",
            );
            return None;
        }
        let Some(saved) = self.remote_hosts.add_manual_route(
            &host_id,
            &relay.relay_url,
            troupe_protocol::ws::RouteKind::Relay,
            now,
        ) else {
            self.remote_hosts.remove_host(&host_id);
            return None;
        };
        // #2844 review: the switch reloads saved hosts from disk, so a host that
        // was not written would vanish with its relay route. Only a persisted
        // host is switched to; otherwise nothing changes and the link can be
        // opened again.
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(err) = crate::remote_hosts::try_save(&self.remote_hosts) {
            log::warn!("[relay-pairing] could not save host {host_id}: {err}");
            self.remote_hosts.remove_host(&host_id);
            self.toast_error(SAVE_FAILED_TITLE, SAVE_FAILED_DETAIL);
            return None;
        }
        #[cfg(target_arch = "wasm32")]
        crate::remote_hosts::save_host(&self.remote_hosts, &saved);
        log::info!("[relay-pairing] saved new host {host_id} with its Troupe Connect relay route");
        Some(saved)
    }
}

#[cfg(test)]
#[path = "relay_pairing_tests.rs"]
mod tests;
