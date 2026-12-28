//! Settings → Troupe MCP over HTTP: the twins of the `troupe_mcp_*` Tauri
//! commands. Both call [`control`], so the desktop and a browser get the same
//! body (`IpcBody`, HTTP 200 for app-level refusals).
//!
//! - `GET  /host/troupe-mcp`: settings, the local listener, connected apps and
//!   recent activity.
//! - `POST /host/troupe-mcp/settings` `{enabled?, allowApprovals?, port?}`
//! - `POST /host/troupe-mcp/clients/forget` `{clientId}`
//!
//! The `/host/` prefix is bearer-gated whenever the host runs a token gate;
//! without one only loopback peers are served. The `POST` routes change host
//! state and take the shared remote-write guard: a non-loopback peer needs
//! `--allow-remote-writes`, and the desktop shared-live host refuses them, so
//! a leaked shared-live link cannot turn Troupe MCP on or let AI answer
//! permission requests.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, State};
use axum::http::request::Parts;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use super::control::{self, ControlError, McpStatus, SettingsChange};
use crate::web::auth::approving_off::{approving_off, approving_off_body};
use crate::web::auth::BearerVerified;
use crate::web::auth::WebAuth;
use crate::web::capabilities::{names_a_proxy, write_decision_with_policy, WriteFlags};
use crate::web::fs_api::{check_local_only_with_policy_and_proof, IpcBody};
use crate::web::host_policy;

pub const STATUS_ROUTE: &str = "/host/troupe-mcp";
pub const SETTINGS_ROUTE: &str = "/host/troupe-mcp/settings";
pub const FORGET_ROUTE: &str = "/host/troupe-mcp/clients/forget";

#[derive(Clone)]
pub struct McpRouteState {
    /// Whether the host runs a bearer-token gate. Without one only loopback
    /// peers are served.
    pub token_gated: bool,
    /// Deployment flags for the remote-write guard on the `POST` routes.
    pub write_flags: WriteFlags,
    /// The host's token gate, to check the host-local credential the Rune
    /// desktop sends, which keeps write access under an administrator's
    /// view-only policy.
    pub web_auth: Option<Arc<WebAuth>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ForgetBody {
    pub client_id: String,
}

pub fn troupe_mcp_settings_router<S>(state: McpRouteState) -> Router<S> {
    Router::new()
        .route(STATUS_ROUTE, get(get_status))
        .route(SETTINGS_ROUTE, post(update_settings))
        .route(FORGET_ROUTE, post(forget_client))
        .with_state(state)
}

pub(crate) fn body(result: Result<McpStatus, ControlError>) -> IpcBody<McpStatus> {
    match result {
        Ok(status) => IpcBody::ok(status),
        Err(error) => IpcBody::err(error.message(), error.code()),
    }
}

/// Whether this request proved it is the host-local desktop channel: a
/// direct loopback connection (no proxy headers), not shared-live, carrying
/// the host-local credential.
fn host_local_proof(state: &McpRouteState, peer: SocketAddr, headers: &HeaderMap) -> bool {
    peer.ip().is_loopback()
        && !state.write_flags.shared_live_writes_denied
        && !names_a_proxy(headers)
        && state.web_auth.as_ref().is_some_and(|gate| {
            headers
                .get(troupe_protocol::HOST_LOCAL_HEADER)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|presented| gate.accepts_host_local(presented))
        })
}

/// `status` as this caller sees it: whether it may change the settings, and
/// whether it runs beside the local listener. A tunnel or proxy forwards
/// traffic from loopback, so neither counts as this computer.
fn for_caller(
    state: &McpRouteState,
    peer: SocketAddr,
    headers: &HeaderMap,
    status: McpStatus,
) -> McpStatus {
    let can_change = write_decision_with_policy(
        peer,
        state.write_flags,
        host_policy::current(),
        host_local_proof(state, peer, headers),
    )
    .is_allowed();
    let here = peer.ip().is_loopback()
        && !state.write_flags.shared_live_writes_denied
        && !names_a_proxy(headers);
    McpStatus {
        can_change,
        same_computer: here && status.local.is_some(),
        ..status
    }
}

/// The refusal for a caller that is not admitted, `None` once it is.
/// `write_route` names a `POST` route, which also has to pass the
/// remote-write guard.
fn refusal(
    state: &McpRouteState,
    parts: &Parts,
    peer: SocketAddr,
    write_route: Option<&str>,
) -> Option<Json<IpcBody<McpStatus>>> {
    let admitted = parts.extensions.get::<BearerVerified>().is_some()
        || (!state.token_gated && crate::web::capabilities::transport_peer(parts, peer).ip().is_loopback());
    if !admitted {
        tracing::warn!(
            target: "termul::web::troupe_mcp",
            peer = %peer,
            "troupe MCP settings request refused: no verified bearer token"
        );
        return Some(Json(IpcBody::err(
            "Troupe MCP settings need the host token",
            "FORBIDDEN",
        )));
    }
    if let Some(route) = write_route {
        if let Some(forbidden) = check_local_only_with_policy_and_proof(
            peer,
            state.write_flags.allow_remote_writes,
            state.write_flags.shared_live_writes_denied,
            host_policy::current(),
            host_local_proof(state, peer, &parts.headers),
            route,
        ) {
            return Some(Json(forbidden));
        }
    }
    None
}

async fn get_status(
    State(state): State<McpRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
) -> Json<IpcBody<McpStatus>> {
    if let Some(refused) = refusal(&state, &parts, peer, None) {
        return refused;
    }
    Json(body(control::status().map(|status| {
        for_caller(&state, peer, &parts.headers, status)
    })))
}

async fn update_settings(
    State(state): State<McpRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
    request: Result<Json<SettingsChange>, JsonRejection>,
) -> Json<IpcBody<McpStatus>> {
    if let Some(refused) = refusal(&state, &parts, peer, Some(SETTINGS_ROUTE)) {
        return refused;
    }
    let Ok(Json(change)) = request else {
        return Json(IpcBody::err(
            "Send enabled, allowApprovals or port.",
            "INVALID_REQUEST",
        ));
    };
    if approving_off(&parts) && change.lets_ai_approve(&super::settings::current()) {
        log::info!("[troupe-mcp] settings change refused: the device may not approve");
        return Json(approving_off_body());
    }
    Json(body(control::apply(change).await.map(|status| {
        for_caller(&state, peer, &parts.headers, status)
    })))
}

async fn forget_client(
    State(state): State<McpRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
    request: Result<Json<ForgetBody>, JsonRejection>,
) -> Json<IpcBody<McpStatus>> {
    if let Some(refused) = refusal(&state, &parts, peer, Some(FORGET_ROUTE)) {
        return refused;
    }
    let Ok(Json(request)) = request else {
        return Json(IpcBody::err("Send clientId.", "INVALID_REQUEST"));
    };
    Json(body(control::forget_client(&request.client_id).map(
        |status| for_caller(&state, peer, &parts.headers, status),
    )))
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
