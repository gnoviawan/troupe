//! The bearer-token gate in front of the API routes.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    extract::{ConnectInfo, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Json, Router,
};

use crate::canvas::bundle_path::{is_bundle_path, redact_canvas_path};
use crate::web::auth::approving_off::ApprovingOff;
use crate::web::auth::{BearerVerified, WebAuth};
use crate::web::capabilities;
use crate::web::host_policy;
use super::http_bridge::HttpBridgeOrigin;

/// Apply the web auth middleware to the router when the gate is active.
/// Public paths (`/health`, `/ws`, `/terminal/ws`, `/oauth/callback`, and all
/// non-API static/SPA paths) always pass — see [`web_auth_gate`]. Generic over
/// the router's (still-missing) state type so both `router` and
/// `router_with_static` can call it before `with_state`.
pub(super) fn maybe_gate_api<S>(web_auth: Option<Arc<WebAuth>>, remote_dir: Option<std::path::PathBuf>, flags: capabilities::WriteFlags, r: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let legacy_gate = web_auth.is_some();
    let auth = web_auth.or_else(|| remote_dir.as_ref().and_then(|_| {
        use base64::Engine;
        let mut bytes = [0; 32];
        getrandom::getrandom(&mut bytes).ok()?;
        let secret = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        Some(Arc::new(WebAuth::new(crate::web::auth::WebAuthToken::new(secret)?)))
    }));
    let r = match auth {
        Some(auth) => {
            let dir = remote_dir.or_else(|| auth.challenge_dir.get().cloned());
            if let Some(dir) = &dir { crate::web::host_secrets::protect_auth_dir(dir); }
            r.layer(middleware::from_fn_with_state((auth, flags, legacy_gate, dir), web_auth_gate))
        }
        None => r,
    };
    r.layer(middleware::from_fn(effective_peer))
}

async fn effective_peer(mut request: Request, next: Next) -> Response {
    if matches!(request.uri().path(), "/ws" | "/terminal/ws") {
        return next.run(request).await;
    }
    if let Some(info) = request.extensions().get::<ConnectInfo<SocketAddr>>().copied() {
        request.extensions_mut().insert(capabilities::TransportPeer(info.0));
        let peer = capabilities::effective_peer(info.0, request.headers());
        request.extensions_mut().insert(ConnectInfo(peer));
    }
    next.run(request).await
}

/// Exact paths that never require the token: the liveness probe, both WS
/// endpoints (they gate in-protocol, after the upgrade), and the OAuth
/// redirect target (the authorization server cannot carry the token).
pub(super) const PUBLIC_PATHS: &[&str] = &["/health", "/ws", "/terminal/ws", "/oauth/callback", "/api/auth/session/challenge", "/api/auth/session", "/api/push/answer"];

/// API route prefixes that require the token when the gate is active
/// (every endpoint). Everything else — the static bundle and
/// SPA client routes — stays public so the login page can load.
const GATED_PREFIXES: &[&str] = &[
    "/host/",
    "/projects",
    "/project/",
    "/mcp-servers",
    "/mcp-catalog/",
    "/fs/",
    "/git/",
    "/github/",
    "/search/",
    "/skills",
    "/log/",
    "/shells",
    "/acp/",
    "/worktree/",
    // Chat link previews (favicon + title) — the host fetches public pages
    // for the caller, so only an authenticated client may ask.
    "/link/",
    // Chat images — the host fetches a public https image for the caller.
    "/chat/",
    // The OpenAPI description of these routes.
    "/openapi.json",
    // Automations and their runs, agents and secrets.
    "/api/automation",
    "/api/telemetry",
    // gh-1105: `/server/config` host-administration reconfigure routes —
    // registered only on the standalone `termul-server` (`server_admin`).
    "/server/",
    // HTML preview sessions. The /preview/<token>/* pages are not under a
    // gated prefix: the session token in the path authorizes them.
    "/html-preview/",
    // The /canvas/ API routes require the token. The /canvas/<id>/* bundle
    // paths are exempt — see [`is_bundle_path`] (canvas-token authed
    // in the sub-router).
    "/canvas/",
    "/connect/",
];

/// Whether `path` is a gated API route. Pure decision fn (unit-testable).
pub(crate) fn requires_token(path: &str) -> bool {
    if PUBLIC_PATHS.contains(&path) {
        return false;
    }
    // Canvas bundle paths carry their own canvas token in the path; the
    // outer bearer gate skips them.
    if is_bundle_path(path) {
        return false;
    }
    GATED_PREFIXES.iter().any(|prefix| path.starts_with(prefix))
}

/// Extract the presented token from the `Authorization: Bearer <token>`
/// header (scheme match is case-insensitive, RFC 7235). There is
/// deliberately NO `?token=` query-param fallback on gated API routes:
/// query strings end up in access logs, proxy logs, and `Referer` headers,
/// which is exactly where a bearer credential must not live. The bootstrap
/// URL carries the token in the URL FRAGMENT (`#token=`) instead —
/// fragments are never sent to the server — and the browser client moves it
/// to localStorage + the `Authorization` header on first load
/// (`src/renderer/lib/web-auth-token.ts`).
fn presented_token(request: &Request) -> Option<String> {
    let value = request.headers().get(axum::http::header::AUTHORIZATION)?;
    let value = value.to_str().ok()?;
    let bytes = value.as_bytes();
    if bytes.len() > 7 && value[..6].eq_ignore_ascii_case("bearer") && bytes[6] == b' ' {
        return Some(value[7..].to_string());
    }
    None
}

const CLIENT_INSTANCE_HEADERS: [&str; 2] = ["x-troupe-client-instance-id", "x-troupe-client-instance"];

fn sanitized_client_hint(value: &str) -> Option<String> {
    let hint = value
        .chars()
        .filter(|ch| !ch.is_control())
        .take(40)
        .collect::<String>()
        .trim()
        .to_string();
    (!hint.is_empty()).then_some(hint)
}

fn client_hint(headers: &axum::http::HeaderMap) -> String {
    for name in CLIENT_INSTANCE_HEADERS {
        if let Some(hint) = headers.get(name).and_then(|value| value.to_str().ok()).and_then(sanitized_client_hint) {
            return hint;
        }
    }
    headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .and_then(sanitized_client_hint)
        .unwrap_or_else(|| "unknown".to_string())
}

/// Whether the request also proves it comes from the host itself: directly
/// from loopback, not over shared-live, with the host-local credential.
fn host_local_request(
    auth: &WebAuth,
    flags: capabilities::WriteFlags,
    peer: SocketAddr,
    headers: &axum::http::HeaderMap,
) -> bool {
    peer.ip().is_loopback()
        && !flags.shared_live_writes_denied
        && !capabilities::names_a_proxy(headers)
        && headers
            .get(troupe_protocol::HOST_LOCAL_HEADER)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|presented| auth.accepts_host_local(presented))
}

/// Axum middleware enforcing the web auth gate on gated API routes. The 401
/// body mirrors the `IpcBody` failure shape (`{success, error, code}`) the
/// renderer's REST helpers parse; the token is never logged or echoed.
async fn web_auth_gate(
    State((auth, flags, legacy_gate, challenge_dir)): State<(Arc<WebAuth>, capabilities::WriteFlags, bool, Option<std::path::PathBuf>)>,
    request: Request,
    next: Next,
) -> Response {
    web_auth_gate_with_policy(State((auth, flags, legacy_gate, challenge_dir)), request, next, host_policy::current()).await
}

async fn web_auth_gate_with_policy(
    State((auth, flags, legacy_gate, challenge_dir)): State<(Arc<WebAuth>, capabilities::WriteFlags, bool, Option<std::path::PathBuf>)>,
    mut request: Request,
    next: Next,
    policy: host_policy::RemotePolicy,
) -> Response {
    if matches!(request.uri().path(), "/api/auth/session/challenge" | "/api/auth/session") {
        let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|p| p.0)
            .unwrap_or_else(|| SocketAddr::from(([127,0,0,1],0)));
        let peer = capabilities::effective_peer(peer, request.headers());
        let result = if let Err(code) = session_admission(peer, capabilities::names_a_proxy(request.headers()), policy) {
            Err(code)
        } else if request.method() != axum::http::Method::POST {
            Err("METHOD_NOT_ALLOWED")
        } else if request.uri().path().ends_with("/challenge") {
            match challenge_dir.as_ref() {
                Some(dir) => auth.sessions.challenge_for(dir.clone(), peer.ip()),
                None => Err("AUTH_UNAVAILABLE"),
            }
        } else {
            match tokio::time::timeout(std::time::Duration::from_secs(5), axum::body::to_bytes(request.into_body(), 16_384)).await {
                Ok(Ok(bytes)) => match serde_json::from_slice(&bytes) {
                    Ok(payload) => auth.sessions.issue_for(&payload, peer, flags, policy),
                    _ => Err("AUTH_INVALID_REQUEST"),
                },
                _ => Err("AUTH_INVALID_REQUEST"),
            }
        };
        return match result {
            Ok(value) => Json(value).into_response(),
            Err(code) => {
                log::warn!("Signed HTTP session exchange refused: {code}");
                (match code { "AUTH_RATE_LIMITED" => StatusCode::TOO_MANY_REQUESTS, "METHOD_NOT_ALLOWED" => StatusCode::METHOD_NOT_ALLOWED, "REMOTE_POLICY_OFF" => StatusCode::FORBIDDEN, _ => StatusCode::UNAUTHORIZED }, Json(serde_json::json!({"success":false,"code":code,"error":code}))).into_response()
            },
        };
    }
    // A bridged `http.invoke` request carries its socket's principal instead
    // of a token. Without one it takes the ordinary path below, exactly like
    // an HTTP request that presents no token.
    if let Some(origin) = request
        .extensions()
        .get::<HttpBridgeOrigin>()
        .filter(|origin| origin.principal.is_some())
        .cloned()
    {
        if let Some(response) = admit_bridged_request(&mut request, origin, flags, policy) {
            return response;
        }
        return next.run(request).await;
    }
    if !requires_token(request.uri().path()) {
        return next.run(request).await;
    }
    // Owner-only device control has no bearer credential of its own: the CLI
    // proves the stronger host-local credential instead. The exact handlers
    // enforce loopback, no-proxy and credential equality themselves, so only
    // their registered paths may pass this outer gate unauthenticated.
    if crate::server_devices_control::is_control_path(request.uri().path()) {
        return next.run(request).await;
    }
    if !legacy_gate && presented_token(&request).is_none() { return next.run(request).await; }
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0)
        .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0)));
    let proxied = capabilities::names_a_proxy(request.headers());
    if !host_policy::token_auth_allowed(peer, proxied) {
        tracing::warn!(
            target: "termul::web::router",
            path = %redact_canvas_path(request.uri().path()),
            "administrator policy refused remote API token authentication"
        );
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "success": false,
                "error": host_policy::ADMIN_OFF_MESSAGE,
                "code": host_policy::REMOTE_POLICY_OFF_CODE,
            })),
        )
            .into_response();
    }
    let presented = presented_token(&request);
    if let Some(token) = presented.as_deref() {
        if !legacy_gate || !auth.accepts(token) {
            match auth.sessions.resolve(token) {
                Ok(device) => {
                    if is_write_request(request.method(), request.uri().path())
                        && (device.access == crate::web::auth::registry::Access::ViewOnly || !capabilities::write_decision_with_policy(peer, flags, host_policy::current(), false).is_allowed()) {
                        log::warn!("Signed HTTP session write refused: peer={peer} route={}", redact_canvas_path(request.uri().path()));
                        return (StatusCode::FORBIDDEN, Json(serde_json::json!({"success":false,"code":"READ_ONLY","error":"Read only"}))).into_response();
                    }
                    if !device.may_approve() && !host_local_request(&auth, flags, peer, request.headers()) {
                        request.extensions_mut().insert(ApprovingOff);
                    }
                    request.extensions_mut().insert(BearerVerified);
                    request.extensions_mut().insert(crate::web::auth::principal::DevicePrincipal::Device {
                        device_id: device.id, access: device.access, approval: device.approval,
                    });
                    return next.run(request).await;
                }
                Err("UNAUTHORIZED") => {}
                Err(code) => {
                    log::warn!("Signed HTTP session request refused: {code}");
                    return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"success":false,"code":code,"error":code}))).into_response();
                },
            }
        }
    }
    if !legacy_gate { return next.run(request).await; }
    let credential = if presented.is_some() { "unknown_bearer" } else { "none" };
    match presented {
        Some(token) if legacy_gate && auth.accepts(&token) => {
            request.extensions_mut().insert(BearerVerified);
            next.run(request).await
        }
        _ => {
            let client = client_hint(request.headers());
            tracing::warn!(
                target: "termul::web::router",
                path = %redact_canvas_path(request.uri().path()),
                method = %request.method(),
                credential = %credential,
                proxied = proxied,
                client = %client,
                "web auth gate refused API request"
            );
            (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({
                    "success": false,
                    "error": "Unauthorized",
                    "code": "UNAUTHORIZED",
                })),
            )
                .into_response()
        }
    }
}



/// Admit an `http.invoke` request (`super::http_bridge`) the way an HTTP
/// request from the same device is admitted: the administrator policy for
/// the socket's peer, then a signed device's write admission (view-only or a
/// peer without write access is refused `READ_ONLY` on a write route, the
/// session-token rule above), then the same `BearerVerified` and
/// [`DevicePrincipal`](crate::web::auth::principal::DevicePrincipal) a
/// session-token request carries; a legacy-token or host-local socket gets
/// the bearer request's `BearerVerified`. `Some` is the refusal.
fn admit_bridged_request(
    request: &mut Request,
    origin: HttpBridgeOrigin,
    flags: capabilities::WriteFlags,
    policy: host_policy::RemotePolicy,
) -> Option<Response> {
    use crate::web::auth::principal::DevicePrincipal;
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or_else(|| SocketAddr::from(([0, 0, 0, 0], 0)), |info| info.0);
    let route = redact_canvas_path(request.uri().path()).into_owned();
    if !host_policy::token_auth_allowed(peer, origin.proxied) {
        log::warn!("Bridged /ws HTTP request refused by the administrator policy: route={route}");
        return Some((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "success": false,
                "error": host_policy::ADMIN_OFF_MESSAGE,
                "code": host_policy::REMOTE_POLICY_OFF_CODE,
            })),
        )
            .into_response());
    }
    if origin.approving_off {
        request.extensions_mut().insert(ApprovingOff);
    }
    match origin.principal {
        Some(DevicePrincipal::Device { device_id, access, approval }) => {
            if is_write_request(request.method(), request.uri().path())
                && (access == crate::web::auth::registry::Access::ViewOnly
                    || !capabilities::write_decision_with_policy(peer, flags, policy, false).is_allowed())
            {
                log::warn!("Bridged /ws HTTP write refused: peer={peer} route={route}");
                return Some((StatusCode::FORBIDDEN, Json(serde_json::json!({"success":false,"code":"READ_ONLY","error":"Read only"}))).into_response());
            }
            request.extensions_mut().insert(BearerVerified);
            request.extensions_mut().insert(DevicePrincipal::Device { device_id, access, approval });
        }
        // A legacy-token or host-local socket: the legacy bearer path below
        // adds `BearerVerified` alone. A host-local socket's own privilege
        // needs the host-local header over HTTP, which a bridged request never
        // carries, so it gets no more than a bearer request.
        Some(DevicePrincipal::Legacy { .. } | DevicePrincipal::HostLocal { .. }) => {
            request.extensions_mut().insert(BearerVerified);
        }
        // The caller sends a principal-less request down the token path.
        None => {}
    }
    None
}

fn session_admission(peer: SocketAddr, proxied: bool, policy: host_policy::RemotePolicy) -> Result<(), &'static str> {
    if host_policy::token_auth_allowed_for_origin(peer, proxied, policy) { Ok(()) }
    else { Err(host_policy::REMOTE_POLICY_OFF_CODE) }
}

// These read APIs use POST to carry structured queries. New POST routes fail
// closed as writes until their read-only behavior is explicitly classified.
fn is_write_request(method: &axum::http::Method, path: &str) -> bool {
    if matches!(*method, axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS) { return false; }
    if *method != axum::http::Method::POST { return true; }
    !matches!(path,
        "/project/icon" | "/link/preview" | "/git/status" | "/git/diff" |
        "/git/log" | "/git/commit-detail" | "/git/commit-file-diff" |
        "/git/commit-context" | "/git/diff-stat" | "/github/context" |
        "/github/items" | "/github/item" | "/github/checks" | "/github/check-log" |
        "/github/repo-meta" | "/worktree/list" | "/worktree/resolve-base-branch" |
        "/worktree/parse-gitignore" | "/search/content" |
        "/mcp-servers/oauth/status" |
        "/api/automations/preview-schedule" | "/api/automation-suggestions/match" |
        "/server/tunnel/status" | "/mcp-catalog/install/form" |
        "/html-preview/alone"
    ) && !(path.starts_with("/api/automations/") && path.ends_with("/ops/preview"))
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod session_tests;
