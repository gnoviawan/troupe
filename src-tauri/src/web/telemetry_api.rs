//! `GET`/`PUT /api/telemetry`: the host's telemetry consent, the HTTP twins
//! of the `telemetry_get`/`telemetry_set` Tauri commands.
//!
//! `/api/telemetry` is bearer-gated whenever the host runs a token gate;
//! without one only loopback peers are served. `PUT` is a host-state write
//! and takes the shared remote-write guard (`check_local_only`).

use std::net::SocketAddr;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, State};
use axum::http::request::Parts;
use axum::routing::get;
use axum::{Json, Router};

use crate::telemetry::{ConsentChange, Telemetry, TelemetryView};
use crate::web::auth::BearerVerified;
use crate::web::capabilities::WriteFlags;
use crate::web::fs_api::{check_local_only, IpcBody};

#[derive(Clone)]
pub struct TelemetryRouteState {
    pub token_gated: bool,
    pub write_flags: WriteFlags,
}

pub fn telemetry_router<S>(state: TelemetryRouteState) -> Router<S> {
    Router::new()
        .route("/api/telemetry", get(get_consent).put(put_consent))
        .with_state(state)
}

fn caller(
    state: &TelemetryRouteState,
    parts: &Parts,
    peer: SocketAddr,
    write: bool,
) -> Result<std::sync::Arc<Telemetry>, Json<IpcBody<TelemetryView>>> {
    let admitted = parts.extensions.get::<BearerVerified>().is_some()
        || (!state.token_gated
            && crate::web::capabilities::transport_peer(parts, peer)
                .ip()
                .is_loopback());
    if !admitted {
        tracing::warn!(target: "telemetry", %peer, "consent request refused: no verified bearer token");
        return Err(Json(IpcBody::err(
            "telemetry consent needs the host token",
            "FORBIDDEN",
        )));
    }
    if write {
        if let Some(forbidden) = check_local_only(
            peer,
            state.write_flags.allow_remote_writes,
            state.write_flags.shared_live_writes_denied,
            "/api/telemetry",
        ) {
            return Err(Json(forbidden));
        }
    }
    crate::telemetry::installed().ok_or_else(|| {
        Json(IpcBody::err(
            "telemetry is not running",
            "TELEMETRY_UNAVAILABLE",
        ))
    })
}

async fn get_consent(
    State(state): State<TelemetryRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
) -> Json<IpcBody<TelemetryView>> {
    match caller(&state, &parts, peer, false) {
        Ok(telemetry) => Json(IpcBody::ok(telemetry.view())),
        Err(refused) => refused,
    }
}

async fn put_consent(
    State(state): State<TelemetryRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
    change: Result<Json<ConsentChange>, JsonRejection>,
) -> Json<IpcBody<TelemetryView>> {
    let telemetry = match caller(&state, &parts, peer, true) {
        Ok(telemetry) => telemetry,
        Err(refused) => return refused,
    };
    let Ok(Json(change)) = change else {
        return Json(IpcBody::err("malformed consent change", "INVALID_CONSENT"));
    };
    match telemetry.update(&change) {
        Ok(view) => Json(IpcBody::ok(view)),
        Err(error) => {
            tracing::warn!(target: "telemetry", %error, "could not save consent");
            Json(IpcBody::err(
                "could not save consent",
                "TELEMETRY_SAVE_FAILED",
            ))
        }
    }
}
