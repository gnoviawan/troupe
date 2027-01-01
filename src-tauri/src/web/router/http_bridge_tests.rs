//! `http.invoke` replays through the gated router exactly like HTTP from the
//! same device: same read body, same write refusal, control routes refused
//! before dispatch, request and response caps.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{HeaderMap, Request, StatusCode},
    routing::{get, post},
    Router,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use tower::ServiceExt;
use troupe_protocol::ws::{HttpInvokeRequest, HTTP_INVOKE_MAX_REQUEST_BYTES, HTTP_INVOKE_MAX_RESPONSE_BYTES};

use super::super::gate::maybe_gate_api;
use super::*;
use crate::web::auth::{
    challenge::register_signed_test_device,
    principal::{DevicePrincipal, RemoteAuth},
    registry::{Access, Approval},
    WebAuth, WebAuthToken,
};
use crate::web::capabilities::WriteFlags;

#[path = "http_bridge_connector_tests.rs"]
mod connectors;

const PEER: &str = "192.0.2.1:8080";

fn peer() -> SocketAddr {
    PEER.parse().unwrap()
}

fn session(auth: &WebAuth, dir: &std::path::Path, id: &str) -> String {
    let device = register_signed_test_device(dir, id, &format!("test-credential-{id}"), Approval::Approved);
    let mut challenge = auth.sessions.challenge(dir.into()).unwrap();
    challenge["carrier"] = serde_json::json!("http");
    let mut proof = device.payload(&challenge);
    proof["nonce"] = challenge["nonce"].clone();
    auth.sessions.issue(&proof).unwrap()["session"].as_str().unwrap().into()
}

struct Rig {
    _dir: tempfile::TempDir,
    file: std::path::PathBuf,
    live: Arc<RemoteAuth>,
    router: Router,
    full_token: String,
    viewer_token: String,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "before").unwrap();
    let (read, write) = (file.clone(), file.clone());
    let routes = Router::new()
        .route(
            "/fs/test",
            get(move || async move { std::fs::read_to_string(read).unwrap() })
                .post(move |body: String| async move {
                    std::fs::write(write, body).unwrap();
                    "written"
                }),
        )
        .route(
            "/fs/headers",
            post(|headers: HeaderMap| async move {
                let has = |name: &str| headers.contains_key(name);
                format!("command={} auth={} cookie={}", has("x-command-id"), has("authorization"), has("cookie"))
            }),
        )
        .route(
            "/fs/approving",
            get(|request: axum::extract::Request| async move {
                let off = request.extensions().get::<crate::web::auth::approving_off::ApprovingOff>().is_some();
                if off { "off" } else { "on" }
            }),
        )
        .route("/fs/size", get(|| async { vec![b'x'; HTTP_INVOKE_MAX_RESPONSE_BYTES] }))
        .route("/fs/oversize", get(|| async { vec![b'x'; HTTP_INVOKE_MAX_RESPONSE_BYTES + 1] }))
        .route("/fs/echo-len", post(|body: axum::body::Bytes| async move { body.len().to_string() }))
        .route("/mcp-servers/call", post(|| async { "called" }))
        .route("/skills", get(|| async { "skill list" }))
        .route("/server/config", get(|| async { "host control" }));
    gated(dir, WriteFlags { allow_remote_writes: true, shared_live_writes_denied: false }, routes)
}

/// `routes` behind the auth gate, with a full-control and a view-only device.
fn gated(dir: tempfile::TempDir, flags: WriteFlags, routes: Router) -> Rig {
    let file = dir.path().join("file");
    let auth = Arc::new(WebAuth::new(WebAuthToken::new("legacy-bearer").unwrap()));
    let live = RemoteAuth::shared(dir.path().into()).unwrap();
    let full_token = session(&auth, dir.path(), "full");
    let viewer_token = session(&auth, dir.path(), "viewer");
    live.approve("viewer", Access::ViewOnly).unwrap();
    let router = maybe_gate_api(
        Some(auth),
        None,
        flags,
        routes.layer(axum::extract::DefaultBodyLimit::max(4 * 1024 * 1024)),
    );
    Rig { _dir: dir, file, live, router, full_token, viewer_token }
}

fn device(rig: &Rig, id: &str) -> HttpBridgeOrigin {
    let device = rig.live.device(id).unwrap();
    HttpBridgeOrigin {
        principal: Some(DevicePrincipal::Device { device_id: device.id, access: device.access, approval: device.approval }),
        proxied: false,
        approving_off: false,
    }
}

fn bridge_request(method: &str, path: &str, body: Option<&[u8]>) -> HttpInvokeRequest {
    HttpInvokeRequest {
        method: method.into(),
        path: path.into(),
        headers: Default::default(),
        body_b64: body.map(|body| B64.encode(body)),
    }
}

async fn direct(rig: &Rig, method: &str, path: &str, token: &str, body: &str) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(peer()));
    let response = rig.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (status, axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec())
}

fn body_of(reply: &troupe_protocol::ws::HttpInvokeReply) -> Vec<u8> {
    B64.decode(&reply.body_b64).unwrap()
}

#[tokio::test]
async fn a_bridged_read_returns_the_same_response_as_direct_http() {
    let rig = rig();
    let (status, body) = direct(&rig, "GET", "/fs/test", &rig.full_token, "").await;
    let reply = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("GET", "/fs/test", None))
        .await
        .unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply.status, 200);
    assert_eq!(body_of(&reply), body);
    assert_eq!(body, b"before");
    assert_eq!(reply.headers.get("content-type").map(String::as_str), Some("text/plain; charset=utf-8"));
}

#[tokio::test]
async fn a_view_only_device_write_is_refused_exactly_as_over_http() {
    let rig = rig();
    let (status, body) = direct(&rig, "POST", "/fs/test", &rig.viewer_token, "after").await;
    let reply = invoke(rig.router.clone(), device(&rig, "viewer"), peer(), bridge_request("POST", "/fs/test", Some(b"after")))
        .await
        .unwrap();
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(reply.status, 403);
    assert_eq!(body_of(&reply), body);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["code"], "READ_ONLY");
    assert_eq!(std::fs::read_to_string(&rig.file).unwrap(), "before");

    let reply = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("POST", "/fs/test", Some(b"after")))
        .await
        .unwrap();
    assert_eq!(reply.status, 200);
    assert_eq!(std::fs::read_to_string(&rig.file).unwrap(), "after");
}

#[tokio::test]
async fn a_bridged_request_without_a_principal_is_unauthorized_like_http_without_a_token() {
    let rig = rig();
    let mut request = bridge_request("GET", "/fs/test", None);
    // A client-supplied credential header is never forwarded.
    request.headers.insert("authorization".into(), "Bearer legacy-bearer".into());
    let reply = invoke(rig.router.clone(), HttpBridgeOrigin { principal: None, proxied: false, approving_off: false }, peer(), request)
        .await
        .unwrap();
    assert_eq!(reply.status, 401);
}

#[tokio::test]
async fn a_view_only_device_lists_skills_but_cannot_write_under_them() {
    let rig = rig();
    let (status, body) = direct(&rig, "GET", "/skills?projectRoot=%2Fapp", &rig.viewer_token, "").await;
    let reply = invoke(
        rig.router.clone(),
        device(&rig, "viewer"),
        peer(),
        bridge_request("GET", "/skills?projectRoot=%2Fapp", None),
    )
    .await
    .unwrap();
    assert_eq!((status, body.as_slice()), (StatusCode::OK, b"skill list".as_slice()));
    assert_eq!((reply.status, body_of(&reply)), (200, b"skill list".to_vec()));

    let reply = invoke(rig.router.clone(), device(&rig, "viewer"), peer(), bridge_request("POST", "/skills", Some(b"{}")))
        .await
        .unwrap();
    assert_eq!(reply.status, 403);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body_of(&reply)).unwrap()["code"], "READ_ONLY");

    let nobody = HttpBridgeOrigin { principal: None, proxied: false, approving_off: false };
    let reply = invoke(rig.router.clone(), nobody, peer(), bridge_request("GET", "/skills", None))
        .await
        .unwrap();
    assert_eq!(reply.status, 401);
}

/// `http.invoke` carries every method, so a write route added under `/skills`
/// would open to the socket with it. The route table is fenced against the
/// router (`openapi`), so it names every route this prefix reaches.
#[test]
fn the_skills_prefix_reaches_read_routes_only() {
    let reached: Vec<(&str, &str)> = crate::web::openapi::ROUTES
        .iter()
        .filter(|route| route.path.starts_with("/skills"))
        .filter(|route| http_invoke_path_allowed(&route.path.replace("{name}", "review")))
        .map(|route| (route.method.as_str(), route.path))
        .collect();
    assert_eq!(reached, [("get", "/skills"), ("get", "/skills/{name}")]);
}

/// Every `/mcp-servers` route starts a server, calls out to the internet or
/// holds a sign-in, so a new one is opened to the socket on purpose or not at
/// all.
#[test]
fn the_socket_reaches_these_mcp_routes_and_no_other() {
    let reached: Vec<(&str, &str)> = crate::web::openapi::ROUTES
        .iter()
        .filter(|route| route.path.starts_with("/mcp-") || route.path.starts_with("/oauth"))
        .filter(|route| http_invoke_path_allowed(route.path))
        .map(|route| (route.method.as_str(), route.path))
        .collect();
    assert_eq!(
        reached,
        [
            ("post", "/mcp-servers/probe"),
            ("post", "/mcp-servers/call"),
            ("post", "/mcp-servers/icons"),
            ("post", "/mcp-servers/oauth/start"),
            ("post", "/mcp-servers/oauth/status"),
            ("post", "/mcp-servers/oauth/disconnect"),
            ("post", "/mcp-servers/oauth/complete"),
        ]
    );
}

#[tokio::test]
async fn a_view_only_device_cannot_call_a_card_tool() {
    let rig = rig();
    let call = || bridge_request("POST", "/mcp-servers/call", Some(b"{}"));
    let reply = invoke(rig.router.clone(), device(&rig, "viewer"), peer(), call()).await.unwrap();
    assert_eq!(reply.status, 403);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body_of(&reply)).unwrap()["code"], "READ_ONLY");
    let reply = invoke(rig.router.clone(), device(&rig, "full"), peer(), call()).await.unwrap();
    assert_eq!((reply.status, body_of(&reply)), (200, b"called".to_vec()));
}

#[tokio::test]
async fn only_allow_listed_headers_reach_the_route() {
    let rig = rig();
    let mut request = bridge_request("POST", "/fs/headers", Some(b""));
    for (name, value) in [("x-command-id", "cmd-1"), ("authorization", "Bearer x"), ("cookie", "a=b")] {
        request.headers.insert(name.into(), value.into());
    }
    let reply = invoke(rig.router.clone(), device(&rig, "full"), peer(), request).await.unwrap();
    assert_eq!(body_of(&reply), b"command=true auth=false cookie=false");
}

#[tokio::test]
async fn control_and_auth_routes_are_refused_before_dispatch() {
    let rig = rig();
    for path in ["/server/config", "/api/auth/session", "/connect/link", "/oauth/callback?code=c&state=s", "/fs/../server/config"] {
        let refusal = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("GET", path, None))
            .await
            .unwrap_err();
        assert_eq!(refusal.code, ROUTE_REFUSED_CODE, "{path}");
    }
    let refusal = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("PATCH", "/fs/test", None))
        .await
        .unwrap_err();
    assert_eq!(refusal.code, INVALID_CODE);
}

#[tokio::test]
async fn request_and_response_bodies_are_capped() {
    let rig = rig();
    let at_cap = vec![b'y'; HTTP_INVOKE_MAX_REQUEST_BYTES];
    let reply = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("POST", "/fs/echo-len", Some(&at_cap)))
        .await
        .unwrap();
    assert_eq!(body_of(&reply), HTTP_INVOKE_MAX_REQUEST_BYTES.to_string().as_bytes());
    let over = vec![b'y'; HTTP_INVOKE_MAX_REQUEST_BYTES + 1];
    let refusal = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("POST", "/fs/echo-len", Some(&over)))
        .await
        .unwrap_err();
    assert_eq!(refusal.code, TOO_LARGE_CODE);

    let reply = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("GET", "/fs/size", None))
        .await
        .unwrap();
    assert_eq!(body_of(&reply).len(), HTTP_INVOKE_MAX_RESPONSE_BYTES);
    let refusal = invoke(rig.router.clone(), device(&rig, "full"), peer(), bridge_request("GET", "/fs/oversize", None))
        .await
        .unwrap_err();
    assert_eq!(refusal.code, TOO_LARGE_CODE);
}

/// A file that opens over the relay can be saved there: also the largest one that `/fs/read`
/// serves, with its newlines and quotes written out in JSON.
#[tokio::test]
async fn the_largest_file_that_opens_can_be_saved() {
    let rig = rig();
    let content = "\"key\": 1\n".repeat(1024 * 1024 / 9);
    let save = serde_json::json!({ "path": "/w/a.json", "content": content, "expected": "0" });
    let save = save.to_string();
    let request = bridge_request("POST", "/fs/echo-len", Some(save.as_bytes()));
    let reply = invoke(rig.router.clone(), device(&rig, "full"), peer(), request).await;
    let reply = reply.unwrap_or_else(|refusal| panic!("{}", refusal.code));
    assert_eq!(body_of(&reply), save.len().to_string().as_bytes());
}

#[tokio::test]
async fn a_bridged_request_carries_the_approving_marker_like_direct_http() {
    let rig = rig();
    rig.live.registry.write().set_can_approve(rig.live.dir(), "full", false).unwrap();
    let (_, body) = direct(&rig, "GET", "/fs/approving", &rig.full_token, "").await;
    assert_eq!(body, b"off");
    for (approving_off, expected) in [(true, b"off".as_slice()), (false, b"on".as_slice())] {
        let origin = HttpBridgeOrigin { approving_off, ..device(&rig, "full") };
        let reply = invoke(rig.router.clone(), origin, peer(), bridge_request("GET", "/fs/approving", None))
            .await
            .unwrap();
        assert_eq!(body_of(&reply), expected);
    }
}
