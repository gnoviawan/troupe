//! `pairing.create`: mint a short-lived pairing URL for a trusted operator.

use super::*;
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
    let Some(route) = env.relay.pairing_route().await else {
        return refusal(id, "PAIRING_UNAVAILABLE", "no LAN listener or tunnel is sharing this host");
    };
    let grant = match auth.create_pairing(principal, access, crate::web::auth::challenge::now(), crate::web::host_policy::current()) {
        Ok(grant) => grant,
        Err(error) => return refusal(id, error.code(), error.code()),
    };
    let host = auth.host();
    let url = match pairing_url(&route, &grant.code, &host.id, &host.public_spki) {
        Ok(url) => url,
        Err(error) => return refusal(id, error.code(), error.code()),
    };
    ok_with_payload(id, &PairingCreateReply { url, expires_at: grant.expires_at })
}
