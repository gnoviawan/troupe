use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::request::Parts;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::telemetry::chat_opens::ChatsOpenedReport;
use crate::telemetry::{ConsentChange, OnboardingStepReport, Telemetry, TelemetryView};
use crate::web::auth::BearerVerified;
use crate::web::capabilities::WriteFlags;
use crate::web::fs_api::{check_local_only, IpcBody};

/// Room for far more than the chats one report may name.
const MAX_CHATS_OPENED_BYTES: usize = 4 * 1024;

#[derive(Clone)]
pub struct TelemetryRouteState {
    pub token_gated: bool,
    pub write_flags: WriteFlags,
}

pub fn telemetry_router<S>(state: TelemetryRouteState) -> Router<S> {
    Router::new()
        .route("/api/telemetry", get(get_consent).put(put_consent))
        .route("/api/telemetry/onboarding-step", post(post_onboarding_step))
        .route(
            "/api/telemetry/chats-opened",
            post(post_chats_opened).layer(DefaultBodyLimit::max(MAX_CHATS_OPENED_BYTES)),
        )
        .with_state(state)
}

fn caller<T>(
    state: &TelemetryRouteState,
    parts: &Parts,
    peer: SocketAddr,
    write: bool,
) -> Result<Arc<Telemetry>, Box<Json<IpcBody<T>>>> {
    let admitted = parts.extensions.get::<BearerVerified>().is_some()
        || (!state.token_gated
            && crate::web::capabilities::transport_peer(parts, peer)
                .ip()
                .is_loopback());
    if !admitted {
        tracing::warn!(target: "telemetry", %peer, "consent request refused: no verified bearer token");
        return Err(Box::new(Json(IpcBody::err(
            "telemetry consent needs the host token",
            "FORBIDDEN",
        ))));
    }
    if write {
        if let Some(forbidden) = check_local_only(
            peer,
            state.write_flags.allow_remote_writes,
            state.write_flags.shared_live_writes_denied,
            "/api/telemetry",
        ) {
            return Err(Box::new(Json(forbidden)));
        }
    }
    crate::telemetry::installed().ok_or_else(|| {
        Box::new(Json(IpcBody::err(
            "telemetry is not running",
            "TELEMETRY_UNAVAILABLE",
        )))
    })
}

async fn get_consent(
    State(state): State<TelemetryRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
) -> Json<IpcBody<TelemetryView>> {
    match caller(&state, &parts, peer, false) {
        Ok(telemetry) => Json(IpcBody::ok(telemetry.view())),
        Err(refused) => *refused,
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
        Err(refused) => return *refused,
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

async fn post_onboarding_step(
    State(state): State<TelemetryRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
    report: Result<Json<OnboardingStepReport>, JsonRejection>,
) -> Json<IpcBody<()>> {
    let telemetry = match caller(&state, &parts, peer, false) {
        Ok(telemetry) => telemetry,
        Err(refused) => return *refused,
    };
    let Ok(Json(report)) = report else {
        return Json(IpcBody::err(
            "malformed onboarding step",
            "INVALID_ONBOARDING_STEP",
        ));
    };
    telemetry.record(report.event());
    Json(IpcBody::ok(()))
}

async fn post_chats_opened(
    State(state): State<TelemetryRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    parts: Parts,
    report: Result<Json<ChatsOpenedReport>, JsonRejection>,
) -> Json<IpcBody<()>> {
    let telemetry = match caller(&state, &parts, peer, false) {
        Ok(telemetry) => telemetry,
        Err(refused) => return *refused,
    };
    take_chats_opened(telemetry, report)
}

fn take_chats_opened(
    telemetry: Arc<Telemetry>,
    report: Result<Json<ChatsOpenedReport>, JsonRejection>,
) -> Json<IpcBody<()>> {
    let Ok(Json(report)) = report else {
        return Json(IpcBody::err(
            "malformed chat open times",
            "INVALID_CHATS_OPENED",
        ));
    };
    tokio::task::spawn_blocking(move || {
        telemetry.count_chat_opens(&report, chrono::Utc::now());
    });
    Json(IpcBody::ok(()))
}

#[cfg(test)]
#[path = "telemetry_api_tests.rs"]
mod tests;
