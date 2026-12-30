//! `GET`/`POST /host/acp-time-limits`: the ACP time limits (turn, quiet turn,
//! new chat, saved chat) a client reads and changes over HTTP, the same
//! in-process overrides the desktop's `acp_set_*_timeout` commands write.
//!
//! Precedence is `TROUPE_ACP_*` environment variable, then the saved choice
//! this route stores, then the default; the reply says which one is in force.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};

use crate::acp::manager::{set_time_limit, time_limits_status, TimeLimit, TimeLimitsStatus};
use crate::web::ws::AppState;

const LOG_TARGET: &str = "troupe::web::acp_time_limits";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LimitsBody {
    success: bool,
    data: TimeLimitsStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LimitsError {
    success: bool,
    error: String,
    code: &'static str,
}

/// The body of `POST /host/acp-time-limits`.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetAcpTimeLimitRequest {
    /// Which limit to change.
    limit: TimeLimit,
    /// Seconds; `null` clears the saved choice.
    secs: Option<u64>,
}

fn limits_ok() -> Response {
    (
        StatusCode::OK,
        Json(LimitsBody {
            success: true,
            data: time_limits_status(),
        }),
    )
        .into_response()
}

fn limits_error(status: StatusCode, error: String, code: &'static str) -> Response {
    (
        status,
        Json(LimitsError {
            success: false,
            error,
            code,
        }),
    )
        .into_response()
}

/// `GET /host/acp-time-limits`: the four limits in force and who set each.
pub(super) async fn acp_time_limits() -> Response {
    let status = time_limits_status();
    tracing::debug!(
        target: LOG_TARGET,
        turn_source = status.turn.source,
        turn_idle_source = status.turn_idle.source,
        session_new_source = status.session_new.source,
        session_reopen_source = status.session_reopen.source,
        "acp time limits probe"
    );
    limits_ok()
}

/// `POST /host/acp-time-limits`: save one limit. View-only peers (shared-live,
/// or a remote peer without `--allow-remote-writes`) are refused with
/// `FORBIDDEN`; `0` or an over-long value with `INVALID_TIME_LIMIT`. A limit
/// the environment sets keeps its value: the reply's `source` stays `env`.
pub(super) async fn set_acp_time_limit(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<SetAcpTimeLimitRequest>,
) -> Response {
    let allowed = crate::web::capabilities::write_decision(
        peer,
        crate::web::capabilities::WriteFlags::from_state(&state),
    )
    .is_allowed();
    if !allowed {
        tracing::info!(
            target: LOG_TARGET,
            limit = body.limit.label(),
            "acp time limit change refused for a view-only peer"
        );
        return limits_error(
            StatusCode::FORBIDDEN,
            "this connection cannot change host settings".to_string(),
            "FORBIDDEN",
        );
    }
    if let Err(refusal) = set_time_limit(body.limit, body.secs) {
        tracing::warn!(
            target: LOG_TARGET,
            limit = body.limit.label(),
            "acp time limit refused: {refusal}"
        );
        return limits_error(StatusCode::BAD_REQUEST, refusal.to_string(), refusal.code());
    }
    let status = time_limits_status();
    tracing::info!(
        target: LOG_TARGET,
        limit = body.limit.label(),
        cleared = body.secs.is_none(),
        locked_by_env = (match body.limit {
            TimeLimit::Turn => status.turn,
            TimeLimit::TurnIdle => status.turn_idle,
            TimeLimit::SessionNew => status.session_new,
            TimeLimit::SessionReopen => status.session_reopen,
        })
        .source
            == "env",
        "acp time limit saved"
    );
    limits_ok()
}
