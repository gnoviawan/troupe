//! `pairing.create`: mint a short-lived pairing URL for a trusted operator.
//! The URL points at a LAN listener or tunnel, or at the hosted web app over
//! the Troupe Connect relay (`remote::connect_pairing`).

use super::*;
use crate::remote::connect_pairing::{relay_pairing_route, relay_pairing_url, RelayPairingRoute};
use crate::web::auth::pairing::{can_create_pairing, pairing_url};
use crate::web::auth::registry::Access;
use troupe_protocol::ws::{PairingCreatePayload, PairingCreateReply};


fn refusal(id: String, code: &str, message: &str) -> WsReply {
    WsReply::err_with_code(id, code.to_string(), message.to_string())
}

/// Run `pairing.create {access}`. Capability classification deliberately
/// delegates trust authorization here: this is neither an ordinary write nor a
/// host-local-only request — approved full-control devices may use it too.
pub(super) async fn handle_pairing_create(id: String, payload: &Value, env: &HandlerEnv) -> WsReply {
    let Some(principal) = env.principal.get() else {
        return refusal(id, "PAIRING_NOT_AUTHORIZED", "only an approved full-control device or the host-local operator may create a pairing");
    };
    if !can_create_pairing(principal) {
        return refusal(id, "PAIRING_NOT_AUTHORIZED", "only an approved full-control device or the host-local operator may create a pairing");
    }
    let payload = match serde_json::from_value::<PairingCreatePayload>(payload.clone()) {
        Ok(payload) => payload,
        Err(_) => return WsReply::err(id, WsErrorCode::Unsupported, "malformed pairing.create payload (want access)"),
    };
    let access = match payload.access {
        troupe_protocol::ws::DeviceAccess::ViewOnly => Access::ViewOnly,
        troupe_protocol::ws::DeviceAccess::FullControl => Access::FullControl,
    };
    let Some(auth) = env.remote_auth() else {
        return refusal(id, "PAIRING_UNAVAILABLE", "this host has no remote device identity");
    };
    let Some(route) = resolve_route(env).await else {
        return refusal(id, "PAIRING_UNAVAILABLE", "no LAN listener, tunnel or Troupe Connect relay is sharing this host");
    };
    let grant = match auth.create_pairing(principal, access, crate::web::auth::challenge::now(), crate::web::host_policy::current()) {
        Ok(grant) => grant,
        Err(error) => return refusal(id, error.code(), error.code()),
    };
    let host = auth.host();
    let url = match &route {
        PairingRoute::Direct(base) => pairing_url(base, &grant.code, &host.id, &host.public_spki),
        PairingRoute::Relay(relay) => relay_pairing_url(relay, &grant.code, &host.id, &host.public_spki),
    };
    let url = match url {
        Ok(url) => url,
        Err(error) => return refusal(id, error.code(), error.code()),
    };
    log::info!(
        "pairing.create: minted a single-use {} pairing link",
        if matches!(route, PairingRoute::Relay(_)) { "Troupe Connect relay" } else { "direct" }
    );
    ok_with_payload(id, &PairingCreateReply { url, expires_at: grant.expires_at })
}

enum PairingRoute {
    /// A LAN listener or tunnel base URL.
    Direct(String),
    /// The hosted web app plus the Connect relay (#2840 H3).
    Relay(RelayPairingRoute),
}

/// The route a new pairing link uses. A relay-only (End-to-end encrypted only)
/// host pairs through the relay; any other host prefers its LAN listener or
/// tunnel and falls back to the relay when it has neither.
async fn resolve_route(env: &HandlerEnv) -> Option<PairingRoute> {
    let relay = env.remote_auth_state_dir().as_deref().and_then(relay_pairing_route);
    if let Some(relay) = relay.as_ref().filter(|r| r.relay_only) {
        return Some(PairingRoute::Relay(relay.clone()));
    }
    if let Some(base) = env.relay.pairing_route().await {
        return Some(PairingRoute::Direct(base));
    }
    relay.map(PairingRoute::Relay)
}
