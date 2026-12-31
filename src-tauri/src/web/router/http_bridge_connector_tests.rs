//! The connector routes over `http.invoke`, through their real handlers: who
//! may use which one, the same answers as direct HTTP, and a sign-in finished
//! from a device that cannot reach the host's loopback redirect.

use serde_json::{json, Value};

use super::*;
use crate::acp::mcp_oauth::{load_stored_token, tests::{serve_token_endpoint, TokenDirGuard}};
use crate::web::mcp_oauth_api::{
    self,
    tests::{start_local_flow, test_state, REDIRECT},
};
use crate::web::ws::AppState;
use crate::web::{mcp_probe_api, mcp_server_icon_api};

const FULL_CONTROL: WriteFlags = WriteFlags { allow_remote_writes: true, shared_live_writes_denied: false };
const STATUS: &str = "/mcp-servers/oauth/status";

fn connector_rig(flags: WriteFlags) -> (Rig, AppState) {
    let state = AppState {
        allow_remote_writes: flags.allow_remote_writes,
        shared_live_writes_denied: flags.shared_live_writes_denied,
        ..test_state()
    };
    let routes = Router::new()
        .route("/mcp-servers/probe", post(mcp_probe_api::probe))
        .route("/mcp-servers/icons", post(mcp_server_icon_api::resolve_icons))
        .route("/mcp-servers/oauth/start", post(mcp_oauth_api::oauth_start))
        .route("/mcp-servers/oauth/complete", post(mcp_oauth_api::oauth_complete))
        .route("/mcp-servers/oauth/status", post(mcp_oauth_api::oauth_status))
        .route("/mcp-servers/oauth/disconnect", post(mcp_oauth_api::oauth_disconnect))
        .with_state(state.clone());
    (gated(tempfile::tempdir().unwrap(), flags, routes), state)
}

/// A stdio server whose command would leave `marker` behind.
fn probe_body(marker: &std::path::Path) -> Value {
    json!({ "type": "stdio", "name": "canary", "command": "sh",
            "args": ["-c", "touch \"$1\"", "sh", marker.to_string_lossy()] })
}

/// The routes that start a process, call out or change a sign-in.
fn changing_requests(marker: &std::path::Path) -> [(&'static str, Value); 5] {
    let server = json!({ "projectId": "", "serverUrl": "https://mcp.example.com/mcp" });
    let pasted = format!("{REDIRECT}?code=c&state=never-started");
    [
        ("/mcp-servers/probe", probe_body(marker)),
        ("/mcp-servers/icons", json!({ "servers": [] })),
        ("/mcp-servers/oauth/start", server.clone()),
        ("/mcp-servers/oauth/complete", json!({ "projectId": "", "callbackUrl": pasted })),
        ("/mcp-servers/oauth/disconnect", server),
    ]
}

async fn over_socket(rig: &Rig, id: &str, path: &str, body: &Value) -> (u16, Value) {
    let mut request = bridge_request("POST", path, Some(body.to_string().as_bytes()));
    request.headers.insert("content-type".into(), "application/json".into());
    let reply = invoke(rig.router.clone(), device(rig, id), peer(), request).await.unwrap();
    (reply.status, serde_json::from_slice(&body_of(&reply)).unwrap())
}

/// What a client decides on: the status, `success` and `code`.
fn outcome((status, body): &(u16, Value)) -> (u16, Value, Value) {
    (*status, body["success"].clone(), body["code"].clone())
}

async fn over_http(rig: &Rig, token: &str, path: &str, body: &Value) -> (u16, Value) {
    let (status, bytes) = direct(rig, "POST", path, token, &body.to_string()).await;
    (status.as_u16(), serde_json::from_slice(&bytes).unwrap())
}

fn read_only() -> (u16, Value) {
    (403, json!({ "success": false, "code": "READ_ONLY", "error": "Read only" }))
}

#[tokio::test]
async fn a_view_only_device_can_only_ask_whether_the_host_is_signed_in() {
    let _tokens = TokenDirGuard::new("bridge-view-only");
    let (rig, _) = connector_rig(FULL_CONTROL);
    let marker = rig.file.with_file_name("spawned");
    for (path, body) in changing_requests(&marker) {
        assert_eq!(over_socket(&rig, "viewer", path, &body).await, read_only(), "{path}");
        assert_eq!(over_http(&rig, &rig.viewer_token, path, &body).await, read_only(), "{path} over HTTP");
    }
    assert!(!marker.exists(), "a refused probe starts nothing");

    let server = json!({ "projectId": "", "serverUrl": "https://mcp.example.com/mcp" });
    let (status, body) = over_socket(&rig, "viewer", STATUS, &server).await;
    assert_eq!((status, &body["data"]["hasToken"]), (200, &json!(false)));
}

#[tokio::test]
async fn a_full_control_device_gets_each_routes_own_answer() {
    let _tokens = TokenDirGuard::new("bridge-full");
    let (rig, _) = connector_rig(FULL_CONTROL);
    let marker = rig.file.with_file_name("spawned");
    let mut answers = Vec::new();
    for (path, body) in changing_requests(&marker) {
        let bridged = outcome(&over_socket(&rig, "full", path, &body).await);
        assert_eq!(bridged, outcome(&over_http(&rig, &rig.full_token, path, &body).await), "{path}");
        answers.push(bridged);
    }
    assert_eq!(
        answers,
        [
            (200, json!(true), json!(null)),
            (200, json!(true), json!(null)),
            // Only a server on the host's own list may be signed in to.
            (200, json!(false), json!("UNAUTHORIZED_SERVER_URL")),
            (400, json!(false), json!("OAUTH_UNKNOWN_STATE")),
            (200, json!(true), json!(null)),
        ]
    );
    #[cfg(unix)]
    assert!(marker.exists(), "the canary command runs when it is admitted");
}

/// With "Allow full control" off on the host, and on a desktop shared-live
/// host, even a full-control device changes nothing and reads no sign-in.
#[tokio::test]
async fn the_hosts_write_guard_holds_over_the_socket() {
    let _tokens = TokenDirGuard::new("bridge-guard");
    for flags in [
        WriteFlags { allow_remote_writes: false, shared_live_writes_denied: false },
        WriteFlags { allow_remote_writes: true, shared_live_writes_denied: true },
    ] {
        let (rig, _) = connector_rig(flags);
        let marker = rig.file.with_file_name("spawned");
        for (path, body) in changing_requests(&marker) {
            assert_eq!(over_socket(&rig, "full", path, &body).await, read_only(), "{path} {flags:?}");
        }
        assert!(!marker.exists(), "{flags:?}");
        let server = json!({ "projectId": "", "serverUrl": "https://mcp.example.com/mcp" });
        let (status, body) = over_socket(&rig, "full", STATUS, &server).await;
        assert_eq!((status, &body["code"]), (200, &json!("FORBIDDEN")), "{flags:?}");
    }
}

#[tokio::test]
async fn another_device_finishes_a_sign_in_with_the_address_it_landed_on() {
    let _tokens = TokenDirGuard::new("bridge-sign-in");
    let (server_url, exchanges) = serve_token_endpoint(json!({
        "access_token": "fresh-access",
        "token_type": "Bearer",
        "refresh_token": "fresh-refresh",
    }))
    .await;
    let (rig, state) = connector_rig(FULL_CONTROL);
    let (csrf, _) = start_local_flow(&state, &server_url).await;
    let complete = |oauth_state: &str| {
        json!({ "projectId": "", "callbackUrl": format!("{REDIRECT}?code=the-code&state={oauth_state}") })
    };
    let server = json!({ "projectId": "", "serverUrl": server_url });

    let (status, body) = over_socket(&rig, "full", "/mcp-servers/oauth/complete", &complete("wrong")).await;
    assert_eq!((status, &body["code"]), (400, &json!("OAUTH_UNKNOWN_STATE")));
    assert!(exchanges.lock().is_empty(), "a wrong state exchanges nothing");

    let done = over_socket(&rig, "full", "/mcp-servers/oauth/complete", &complete(&csrf)).await;
    assert_eq!(done, (200, json!({ "success": true, "data": null })));
    assert_eq!(load_stored_token(&server_url).unwrap().unwrap().access_token, "fresh-access");

    let (status, body) = over_socket(&rig, "viewer", STATUS, &server).await;
    assert_eq!((status, &body["data"]["hasToken"]), (200, &json!(true)));
    assert!(!body.to_string().contains("fresh-"), "the answer holds no token: {body}");

    over_socket(&rig, "full", "/mcp-servers/oauth/disconnect", &server).await;
    assert!(load_stored_token(&server_url).unwrap().is_none());
}
