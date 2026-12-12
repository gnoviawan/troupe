//! Relay pairing links (#2840 H3).
//!
//! A host that pairs over the Troupe Connect relay adds two fields to the
//! usual `pair=<code>&host=<id>&key=<fingerprint>` fragment:
//! `spki=<host public key>` and `relay=<Connect origin>`. The key is only
//! usable when its fingerprint equals `key`, which [`from_fragment`] checks.

use super::{Pairing, host_fingerprint, percent_decode};

/// The relay fields of a pairing link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayLink {
    /// The host's full public key (base64url SPKI DER).
    pub public_spki: String,
    /// The Troupe Connect origin that relays to the host.
    pub relay: String,
}

/// Read `spki` and `relay` from a pairing `fragment` whose `pairing` was
/// already parsed. `None` for a direct (LAN or tunnel) link, or when the key
/// does not match the link's fingerprint.
#[must_use]
pub fn from_fragment(fragment: &str, pairing: &Pairing) -> Option<RelayLink> {
    let fragment = fragment.strip_prefix('#').unwrap_or(fragment);
    let mut public_spki = None;
    let mut relay = None;
    for part in fragment.split('&') {
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        match name {
            "spki" => public_spki = percent_decode(value).ok(),
            "relay" => relay = percent_decode(value).ok(),
            _ => {}
        }
    }
    let (public_spki, relay) = (public_spki?, relay?);
    if public_spki.is_empty() || relay.is_empty() {
        return None;
    }
    if host_fingerprint(&public_spki).ok()? != pairing.fingerprint {
        return None;
    }
    Some(RelayLink { public_spki, relay })
}

#[cfg(test)]
#[path = "device_relay_link_tests.rs"]
mod tests;
