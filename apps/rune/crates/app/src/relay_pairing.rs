//! Pairing without GitHub over the Troupe Connect relay (#2840 H3), Rune side.
//!
//! A host that pairs over the relay hands out
//! `{app}/c/{hostId}/#pair=…&host=…&key=…&spki=…&relay=…`. Pasted into the
//! native host switcher, Rune saves that host with its pinned key and a manual
//! `relay` route, then switches to it with the pairing code in memory. The
//! route race takes the relay route (the only one the code may ride, see
//! `route_race_config_for`), runs the E2EE handshake pinned to `spki`, and
//! redeems the code inside the encrypted channel. Rune on the web hands the
//! link to the hosted web app instead, which does the same.

use client::device::Pairing;
use model::remote::normalize_route_url;

use crate::State;

/// Copy shown when a relay pairing link is malformed or its key does not match.
pub(crate) const INVALID_RELAY_LINK: &str =
    "This pairing link is damaged. Ask for a new pairing code on the other computer.";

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
    /// Save the relay pairing link's host and switch to it with the code in memory.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn open_relay_pairing(&mut self, relay: RelayPairing) {
        let now = crate::ids::now_ms() as u64;
        let host_id = relay.pairing.host_id.clone();
        let display_name = self
            .remote_hosts
            .get(&host_id, now)
            .map_or_else(|| "Troupe computer".to_owned(), |host| host.display_name);
        let identity = troupe_protocol::ws::AuthHost {
            id: host_id.clone(),
            display_name,
            public_spki: relay.public_spki.clone(),
            generation: 1,
        };
        if let Err(err) = self.remote_hosts.upsert_host(&identity, &[], now) {
            log::warn!("[relay-pairing] not pairing with {host_id}: {err}");
            self.toast_error(
                "This computer's key changed",
                "Remove it from your computers, then use a new pairing link.",
            );
            return;
        }
        let Some(saved) = self.remote_hosts.add_manual_route(
            &host_id,
            &relay.relay_url,
            troupe_protocol::ws::RouteKind::Relay,
            now,
        ) else {
            return;
        };
        crate::remote_hosts::save_host(&self.remote_hosts, &saved);
        log::info!("[relay-pairing] saved host {host_id} with its Troupe Connect relay route");
        #[cfg(test)]
        self.host_switcher.relay_pairing_hosts.push(host_id.clone());

        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(wake) = self.waker.clone() else {
                return;
            };
            let Some(base_url) = saved
                .routes
                .iter()
                .find(|route| route.kind == troupe_protocol::ws::RouteKind::Relay)
                .and_then(|route| model::remote::route_endpoint_base(route, &host_id))
            else {
                return;
            };
            let device = crate::remote_hosts::native_relay_device_auth(relay.pairing);
            let config = client::Config {
                base_url,
                token: None,
                device_id: self.device_id.clone(),
                client_instance_id: format!("rune-{}", crate::ids::uuid()),
                seed: crate::seed(),
                host_local: None,
                device,
            };
            crate::reload_for_host(self, wake, host_id, false, Some(config));
        }
    }
}

#[cfg(test)]
#[path = "relay_pairing_tests.rs"]
mod tests;
