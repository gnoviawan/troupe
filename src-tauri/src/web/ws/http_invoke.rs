//! `/ws` `http.invoke`: one workspace HTTP request carried inside the socket.
//!
//! A client whose route is an end-to-end-encrypted-only Troupe Connect relay
//! cannot send plaintext HTTP, so it sends its file, git, worktree, project,
//! search, skill and connector requests here; the encrypted channel carries
//! them. The request is replayed through this host's own router
//! (`web::router::http_bridge`) with the socket's principal and effective peer
//! attached, so the outcome is the one the same device would get over HTTP.

use std::net::SocketAddr;

use troupe_protocol::ws::HttpInvokeRequest;

use crate::web::auth::principal::{DevicePrincipal, DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE};
use crate::web::router::http_bridge::{
    invoke, route_of, HttpBridgeOrigin, INVALID_CODE, UNAVAILABLE_CODE,
};

use super::*;

/// The socket's principal with a signed device's access and approval read
/// from the live registry, so an access change since `authenticate` applies
/// to the next bridged request. `Err` when the device is gone, revoked or no
/// longer approved, as `Sessions::resolve_at` refuses it over HTTP.
fn live_principal(env: &HandlerEnv) -> Result<Option<DevicePrincipal>, ()> {
    let Some(principal) = env.principal.get().cloned() else {
        return Ok(None);
    };
    let DevicePrincipal::Device { device_id, .. } = &principal else {
        return Ok(Some(principal));
    };
    let Some(auth) = env.remote_auth() else {
        return Ok(Some(principal));
    };
    match auth.device(device_id) {
        Some(device)
            if !device.revoked
                && matches!(device.approval, crate::web::auth::registry::Approval::Approved) =>
        {
            Ok(Some(DevicePrincipal::Device {
                device_id: device.id,
                access: device.access,
                approval: device.approval,
            }))
        }
        _ => Err(()),
    }
}

/// Serve one `http.invoke` and return its reply. `peer` and `proxied` are the
/// connection's effective peer and proxy posture.
pub(super) async fn handle_http_invoke(
    id: String,
    payload: &Value,
    env: &HandlerEnv,
    peer: SocketAddr,
    proxied: bool,
) -> WsReply {
    let request: HttpInvokeRequest = match serde_json::from_value(payload.clone()) {
        Ok(request) => request,
        Err(error) => {
            return WsReply::err_with_code(id, INVALID_CODE, format!("invalid http.invoke payload: {error}"));
        }
    };
    let Some(router) = env.connections.http_bridge() else {
        warn!(target: "termul::web::ws", request_id = %id, "http.invoke refused: this host serves no HTTP router");
        return WsReply::err_with_code(id, UNAVAILABLE_CODE, "this host cannot serve workspace requests over the socket");
    };
    let principal = match live_principal(env) {
        Ok(principal) => principal,
        Err(()) => return WsReply::err_with_code(id, DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE),
    };
    let device = principal
        .as_ref()
        .map_or_else(String::new, |principal| ClientIdentity::log_label(principal.device_id()));
    // Boundary log: method, route and device label only. The query names
    // file paths and the body carries file contents.
    let method = request.method.clone();
    let route = route_of(&request.path).to_string();
    let started = std::time::Instant::now();
    let approving_off = super::dispatch::approve_capability_refusal(&id, env).is_some();
    let origin = HttpBridgeOrigin { principal, proxied, approving_off };
    let result = invoke(router, origin, peer, request).await;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match result {
        Ok(reply) => {
            debug!(
                target: "termul::web::ws",
                request_id = %id, method = %method, route = %route, device_id = %device,
                status = reply.status, elapsed_ms,
                "http.invoke served"
            );
            WsReply::ok(id, Some(serde_json::to_value(reply).unwrap_or_else(|_| json!({}))))
        }
        Err(refusal) => {
            warn!(
                target: "termul::web::ws",
                request_id = %id, method = %method, route = %route, device_id = %device,
                code = refusal.code, elapsed_ms,
                "http.invoke refused"
            );
            WsReply::err_with_code(id, refusal.code, refusal.message)
        }
    }
}
