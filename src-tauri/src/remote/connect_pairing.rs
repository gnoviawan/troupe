//! Pairing over the Troupe Connect relay (#2840 H3).
//!
//! A linked host whose outbound relay is connected can pair a device that has
//! no GitHub account and no direct route. The pairing link opens the hosted
//! web app at `{app}/pair`; the host id and everything secret ride in the URL
//! fragment, which browsers never send to a server, so neither the app host nor
//! the Connect edge sees the code:
//!
//! `{app}/pair#pair={code}&host={hostId}&key={fingerprint}&spki={hostSpki}&relay={connectOrigin}`
//!
//! The device opens an unauthenticated relay `/ws` channel to
//! `{connectOrigin}/v1/relay/{hostId}/ws`, completes the E2EE handshake pinned
//! to `spki` (whose fingerprint must equal `key`), and redeems the code inside
//! the encrypted channel. The host gates that channel exactly like a LAN or
//! tunnel socket: pairing-code rate limits, single use, and host approval.

use std::path::Path;
use std::sync::atomic::Ordering;

use crate::remote::connect_service::runtime_for_dir;
use crate::web::auth::connect_grant::{
    allowed_app_origins_for_config, validate_connect_url, ConnectConfigFile,
};
use crate::web::auth::pairing::{pairing_url, Error};

/// Where a relay pairing link sends the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayPairingRoute {
    /// Hosted web app origin (`https://app.usetroupe.dev`).
    pub app_url: String,
    /// Connect origin that relays `/v1/relay/{hostId}/ws`.
    pub connect_url: String,
    /// `true` when the host is End-to-end encrypted only: the relay is then the
    /// only pairing route, even when a LAN listener or tunnel exists.
    pub relay_only: bool,
}

/// The relay pairing route for the Connect configuration in `state_dir`, or
/// `None` when the host is not linked or its relay is not connected.
#[must_use]
pub fn relay_pairing_route(state_dir: &Path) -> Option<RelayPairingRoute> {
    let cfg = ConnectConfigFile::load(state_dir).ok().flatten()?;
    let connected = runtime_for_dir(state_dir)
        .relay_connected
        .load(Ordering::Relaxed);
    relay_pairing_route_for(&cfg, connected)
}

/// Pure form of [`relay_pairing_route`].
#[must_use]
pub fn relay_pairing_route_for(
    cfg: &ConnectConfigFile,
    relay_connected: bool,
) -> Option<RelayPairingRoute> {
    if !cfg.linked || cfg.host_link_token.is_none() || !relay_connected {
        return None;
    }
    let connect_url = validate_connect_url(&cfg.connect_url).ok()?;
    let app_url = allowed_app_origins_for_config(cfg).into_iter().next()?;
    Some(RelayPairingRoute {
        app_url,
        connect_url,
        relay_only: cfg.e2ee_only,
    })
}

/// Whether the host in `state_dir` is End-to-end encrypted only, so it pairs
/// through the relay alone. Read apart from relay availability (#2844 review):
/// a relay-only host whose relay is down has no pairing route at all.
///
/// `Ok(false)` when the host has no Connect configuration (direct pairing is
/// fine); `Err` when `connect.json` exists but cannot be read, so the caller
/// fails closed instead of handing out a direct link (#2844 review).
///
/// # Errors
/// The configuration load error.
pub fn relay_only_pairing(state_dir: &Path) -> Result<bool, String> {
    match ConnectConfigFile::load(state_dir) {
        Ok(None) => Ok(false),
        Ok(Some(cfg)) => Ok(relay_only_pairing_for(&cfg)),
        Err(err) => Err(format!("{err:?}")),
    }
}

/// Pure form of [`relay_only_pairing`].
#[must_use]
pub fn relay_only_pairing_for(cfg: &ConnectConfigFile) -> bool {
    cfg.linked && cfg.e2ee_only
}

/// The route a new pairing link uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingRoute {
    /// A LAN listener or tunnel base URL.
    Direct(String),
    /// The hosted web app plus the Connect relay (#2840 H3).
    Relay(RelayPairingRoute),
}

/// A relay-only host pairs through the relay, or not at all when its relay is
/// unavailable; any other host prefers its LAN listener or tunnel and falls
/// back to the relay when it has neither.
#[must_use]
pub fn pick_pairing_route(
    relay_only: bool,
    relay: Option<RelayPairingRoute>,
    direct: Option<String>,
) -> Option<PairingRoute> {
    if relay_only {
        return relay.map(PairingRoute::Relay);
    }
    direct
        .map(PairingRoute::Direct)
        .or_else(|| relay.map(PairingRoute::Relay))
}

/// The hosted app path a relay pairing link opens. No app route claims it (the
/// chat route is `/c/:sessionId`), and the host id stays in the fragment.
pub const RELAY_PAIRING_PATH: &str = "/pair";

/// The single-use relay pairing link for `code`.
///
/// # Errors
/// [`Error::Unavailable`] when `public_spki` is not valid base64url.
pub fn relay_pairing_url(
    route: &RelayPairingRoute,
    code: &str,
    host_id: &str,
    public_spki: &str,
) -> Result<String, Error> {
    let app = route.app_url.trim_end_matches('/');
    let direct = pairing_url(app, code, host_id, public_spki)?;
    let fragment = direct.find('#').map_or("", |at| &direct[at..]);
    Ok(format!(
        "{app}{RELAY_PAIRING_PATH}{fragment}&spki={}&relay={}",
        percent_encode(public_spki),
        percent_encode(&route.connect_url)
    ))
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
#[path = "connect_pairing_tests.rs"]
mod tests;
