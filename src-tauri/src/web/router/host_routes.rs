//! Host-level routes: the `/health` capability probe and the idle-chat
//! window setting.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::{Deserialize, Serialize};

use crate::web::host_policy;
use crate::web::ws::AppState;

/// Liveness + capability probe for the ACP web server. Returns JSON so the
/// web client can discover the server's write-admission policy
/// (`allowRemoteWrites`) instead of guessing from `window.location.hostname`
/// (wrong for Cloudflare tunnel domains). The admission bool mirrors the
/// EXACT per-request `check_local_only` admission for the requesting peer:
/// `!shared_live_writes_denied && (peer.is_loopback() || allow_remote_writes)`.
/// A loopback peer (e.g. a `localhost` browser on the standalone server, no
/// opt-in) is admitted regardless of `allow_remote_writes`, so `/health`
/// reports `true` for it — matching what its `/worktree/*` writes would face.
/// Desktop shared-live sets `shared_live_writes_denied` when sharing is
/// view-only, so it reports `false` for every peer (writes are genuinely
/// denied there); sharing with full control clears it, so tunnelled
/// (loopback) peers report `true`.
///
/// `setupRequired` (gh-1105) is always `false` here: the normal-mode router
/// registers no `/setup/*` routes, so advertising `true` would mount the
/// onboarding wizard against endpoints that 404 — bricking the client for
/// exactly the not-yet-persisted standalone installs the flag was meant to
/// help (an explicit-argv install, or a config file deleted post-boot).
/// Reconfiguration of a running server goes through `/server/config` and
/// Settings → Server instead. Only the setup-mode router's own `/health`
/// (`web::setup`) reports `true`.
pub(super) async fn health_check(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    rune_client: Option<Extension<RuneClientOn>>,
) -> impl IntoResponse {
    // The same predicate `/ws`, `/terminal/ws` and the write routes use.
    let allow = crate::web::capabilities::write_decision(
        peer,
        crate::web::capabilities::WriteFlags::from_state(&state),
    )
    .is_allowed();
    // Durable boundary log (AGENTS.md): record the capability-admission
    // decision. No peer address or credentials logged — only the decision
    // + whether the deployment-mode deny or opt-in governed it.
    tracing::debug!(
        target: "termul::web::router",
        allow_remote_writes = allow,
        shared_live_denied = state.shared_live_writes_denied,
        opt_in = state.allow_remote_writes,
        "health capability probe",
    );
    // The durable remote host id, when this host already carries one —
    // `/health` is the route probe's last word on WHO answered, so a saved
    // host's route wins only when the reply names the pinned identity. The
    // runtime caches a loaded id (stable across resets; a not-yet-created
    // identity is re-checked), so a polled probe does not re-read and
    // re-validate `remote/identity.json` on every request. Read-only: the
    // probe must never create identity state.
    let host_id = state.connections.remote_host_id();
    (
        StatusCode::OK,
        Json(HealthBody {
            status: "ok",
            allow_remote_writes: allow,
            case_insensitive_paths: PATHS_CASE_INSENSITIVE_BY_TARGET,
            setup_required: false,
            standalone_server: state.server_admin.is_some(),
            rune_client: rune_client.is_some_and(|Extension(RuneClientOn(on))| on),
            remote_policy: host_policy::current().as_str(),
            host_id,
        }),
    )
}

/// The source of truth for the web client's path case rule (#641). A per-volume
/// probe would need a path, and `/health` is host-wide.
const PATHS_CASE_INSENSITIVE_BY_TARGET: bool = cfg!(any(windows, target_os = "macos"));

/// `GET /health` response body.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HealthBody {
    status: &'static str,
    allow_remote_writes: bool,
    case_insensitive_paths: bool,
    /// `true` only on the setup-mode router (`web::setup`); normal mode
    /// always reports `false` — see [`health_check`].
    #[schemars(description = r#"`true` only while the server runs in first-run setup mode; `false` once it is configured."#)]
    setup_required: bool,
    /// `true` when served by standalone `troupe-server`; `false` on the
    /// desktop shared-live host.
    #[schemars(description = r#"`true` when served by standalone `troupe-server`; `false` on desktop shared-live remote."#)]
    standalone_server: bool,
    /// `true` when this host serves the Rune web client at `/rune/`.
    #[schemars(description = r#"`true` when this host serves the experimental Rune web client at `/rune/`, so `/?ui=rune` switches this device to it."#)]
    rune_client: bool,
    /// Administrator remote-access policy pinned at startup (`unrestricted`, `view-only`, or `off`).
    #[schemars(description = r#"Administrator remote-access policy pinned at startup: `unrestricted`, `view-only`, or `off`."#)]
    remote_policy: &'static str,
    /// The host's durable remote identity id, when one exists. A route probe
    /// pins a saved host to this value; `null` means the host never created
    /// remote identity state.
    #[schemars(description = r#"The host's durable remote identity id when one exists; a route probe pins a saved host to this value, and `null` means no remote identity was ever created."#)]
    host_id: Option<String>,
}

/// Whether the router serves the Rune web client, for `/health`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RuneClientOn(pub bool);

/// `GET /host/agent-idle-window` — the live idle-chat window. Same `IpcResult`
/// envelope as the other host reads so the web client can parse it with
/// `getJson`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentIdleWindowBody {
    success: bool,
    data: crate::web::agent_reaper::AgentIdleWindowStatus,
}

pub(super) async fn agent_idle_window() -> impl IntoResponse {
    let data = crate::web::agent_reaper::resolved_agent_idle_window();
    tracing::debug!(
        target: "termul::web::agent_reaper",
        secs = data.secs,
        source = data.source,
        "agent idle window probe"
    );
    (StatusCode::OK, Json(idle_window_ok(data)))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetAgentIdleWindowRequest {
    secs: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentIdleWindowError {
    success: bool,
    error: String,
    code: String,
}

fn idle_window_ok(data: crate::web::agent_reaper::AgentIdleWindowStatus) -> AgentIdleWindowBody {
    AgentIdleWindowBody {
        success: true,
        data,
    }
}

/// `POST /host/agent-idle-window` — save the Settings choice. A flag or
/// `$TERMUL_AGENT_IDLE_REAP_SECS` keeps the live window. View-only peers
/// (shared-live, or a remote peer without `--allow-remote-writes`) are refused.
pub(super) async fn set_agent_idle_window(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<SetAgentIdleWindowRequest>,
) -> Response {
    let allowed = crate::web::capabilities::write_decision(
        peer,
        crate::web::capabilities::WriteFlags::from_state(&state),
    )
    .is_allowed();
    if !allowed {
        tracing::info!(
            target: "termul::web::agent_reaper",
            "agent idle window change refused for a view-only peer"
        );
        return (
            StatusCode::FORBIDDEN,
            Json(AgentIdleWindowError {
                success: false,
                error: "this connection cannot change host settings".to_string(),
                code: "FORBIDDEN".to_string(),
            }),
        )
            .into_response();
    }
    if matches!(body.secs, Some(0)) {
        return (
            StatusCode::BAD_REQUEST,
            Json(AgentIdleWindowError {
                success: false,
                error: "agent idle window must be greater than 0 seconds".to_string(),
                code: "INVALID_IDLE_WINDOW".to_string(),
            }),
        )
            .into_response();
    }
    crate::web::agent_reaper::set_agent_idle_window_override(body.secs);
    let data = crate::web::agent_reaper::resolved_agent_idle_window();
    (StatusCode::OK, Json(idle_window_ok(data))).into_response()
}
