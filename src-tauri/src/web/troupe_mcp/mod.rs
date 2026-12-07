//! Troupe MCP: the host as an MCP server that other AI apps (Claude Code,
//! Cursor, Codex, ChatGPT, claude.ai, …) add as a connector to start and
//! follow chats in Troupe (gnoviawan/troupe#2314).
//!
//! Served over Streamable HTTP at `/mcp` by rmcp's [`StreamableHttpService`]
//! (protocol 2026-07-28, stateless, and the older session-based versions).
//! Every request passes [`mcp_gate`] first:
//! - Troupe MCP is off (the default) → `503`.
//! - The host has no access token → `503`. `/mcp` never runs ungated, even on
//!   loopback: any local process or web page can reach loopback.
//! - A missing or wrong `Authorization: Bearer` token → `401` with
//!   `WWW-Authenticate: Bearer`.
//!
//! rmcp then refuses any request that carries an `Origin` header with `403`:
//! AI apps call `/mcp` from their own process or servers, never from a web
//! page, so a browser origin is a DNS-rebinding or cross-site attempt. The
//! token is never logged.

pub mod api;
pub mod clients;
pub mod control;
pub mod discovery;
pub mod local;
pub mod server;
pub mod settings;
pub mod shim;

use std::sync::Arc;

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};

use crate::acp::thread_control::ThreadControl;
use crate::web::auth::WebAuth;
use crate::web::capabilities::WriteFlags;
use server::TroupeMcpServer;

/// The path Troupe MCP is served at.
pub const MCP_PATH: &str = "/mcp";
/// Largest request body `/mcp` reads.
const MAX_REQUEST_BYTES: usize = 1024 * 1024;

/// Where the tools find the host's thread control service.
pub type ControlSource = Arc<dyn Fn() -> Option<Arc<ThreadControl>> + Send + Sync>;

/// Which listener serves `/mcp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exposure {
    /// The desktop's own loopback listener: rmcp also checks that `Host` is a
    /// loopback name, and every caller may use the write tools.
    LocalOnly,
    /// The shared web router, whose host allowlist already checked `Host`.
    /// The write tools follow the host's remote-write rules per caller.
    Shared(WriteFlags),
}

/// `/mcp` with the gate, for `auth` (the host's access token, if it has one).
pub fn router<S>(auth: Option<Arc<WebAuth>>, exposure: Exposure) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router_with(
        auth,
        exposure,
        Arc::new(crate::acp::thread_control::installed),
    )
}

/// [`router`] with the thread control service named, for tests.
pub fn router_with<S>(
    auth: Option<Arc<WebAuth>>,
    exposure: Exposure,
    control: ControlSource,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let mut config = StreamableHttpServerConfig::default()
        .enforce_origin_validation()
        .with_max_request_body_bytes(MAX_REQUEST_BYTES);
    let writes = match exposure {
        Exposure::LocalOnly => None,
        Exposure::Shared(flags) => {
            config = config.disable_allowed_hosts();
            Some(flags)
        }
    };
    let service = StreamableHttpService::new(
        move || {
            control()
                .map(|control| TroupeMcpServer::new(control, writes))
                .ok_or_else(|| std::io::Error::other("chats are not available on this Troupe host"))
        },
        Arc::new(LocalSessionManager::default()),
        config,
    );
    Router::new()
        .nest_service(MCP_PATH, service)
        .layer(middleware::from_fn_with_state(auth, mcp_gate))
}

/// Refuse `/mcp` while it is off, without a host token, or without the right
/// bearer token. See the module docs.
async fn mcp_gate(
    State(auth): State<Option<Arc<WebAuth>>>,
    request: Request,
    next: Next,
) -> Response {
    if !settings::is_enabled() {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "MCP_OFF",
            "Troupe MCP is turned off. Turn it on in Troupe: Settings → Troupe MCP.",
        );
    }
    // The administrator's `off` policy refuses token sign-in from anywhere
    // but a direct loopback peer, as the API gate does for its routes.
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0)
        .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0)));
    let proxied = crate::web::capabilities::names_a_proxy(request.headers());
    if let Some(refused) = policy_refusal(peer, proxied, crate::web::host_policy::current()) {
        return refused;
    }
    let Some(auth) = auth else {
        log::warn!("[troupe-mcp] refused a request: this host has no access token");
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "MCP_NO_TOKEN",
            "This Troupe host has no access token, so Troupe MCP cannot check who is calling. \
             Start troupe-server with --web-auth-token.",
        );
    };
    match bearer(&request) {
        Some(token) if auth.accepts(token) => next.run(request).await,
        presented => {
            log::warn!(
                "[troupe-mcp] refused a request: {}",
                if presented.is_some() {
                    "wrong token"
                } else {
                    "no token"
                }
            );
            let mut response = refuse(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Troupe MCP needs the access token in an Authorization: Bearer header.",
            );
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Bearer realm=\"troupe\""),
            );
            response
        }
    }
}

/// The administrator's `off` policy: token sign-in only from a direct loopback
/// peer, as the API gate allows.
fn policy_refusal(
    peer: SocketAddr,
    proxied: bool,
    policy: crate::web::host_policy::RemotePolicy,
) -> Option<Response> {
    if crate::web::host_policy::token_auth_allowed_for_origin(peer, proxied, policy) {
        return None;
    }
    log::warn!("[troupe-mcp] refused a request: the administrator policy turns remote access off");
    Some(refuse(
        StatusCode::FORBIDDEN,
        crate::web::host_policy::REMOTE_POLICY_OFF_CODE,
        crate::web::host_policy::ADMIN_OFF_MESSAGE,
    ))
}

/// The token of an `Authorization: Bearer <token>` header (scheme matched
/// case-insensitively, RFC 7235).
fn bearer(request: &Request) -> Option<&str> {
    let value = request
        .headers()
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let (scheme, token) = value.split_once(' ')?;
    // RFC 7235 allows one or more spaces after the scheme.
    let token = token.trim_start_matches(' ');
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({ "error": message, "code": code })),
    )
        .into_response()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "shim_tests.rs"]
mod shim_tests;
