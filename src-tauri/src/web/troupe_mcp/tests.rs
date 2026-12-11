use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::settings::{self, McpSettings, DEFAULT_PORT};
use super::{router_with, Exposure, MCP_PATH};
use crate::acp::thread_control::ThreadControl;
use crate::acp::AcpManager;
use crate::web::auth::{WebAuth, WebAuthToken};
use crate::web::project_registry::{ProjectRegistry, ProjectSummary};
use crate::web::WsRelaySink;

const TOKEN: &str = "test-token-0123456789";

/// The on/off switch is process-wide; tests that flip it run one at a time.
pub(super) static SWITCH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn control() -> Arc<ThreadControl> {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let control = ThreadControl::for_test(&acp, &relay, &tokio::runtime::Handle::current());
    let registry = Arc::new(ProjectRegistry::new());
    registry.set(
        vec![ProjectSummary {
            id: "p1".into(),
            name: "Troupe".into(),
            color: "blue".into(),
            path: Some("/work/troupe".into()),
            is_archived: false,
            is_default: true,
        }],
        Some("p1".into()),
    );
    control.set_registry_for_test(registry);
    // The manager lives as long as the test needs it.
    std::mem::forget(acp);
    control
}

fn app(auth: Option<&str>) -> axum::Router {
    let control = control();
    router_with(
        auth.map(|token| Arc::new(WebAuth::new(WebAuthToken::new(token).unwrap()))),
        Exposure::LocalOnly,
        Arc::new(move || Some(Arc::clone(&control))),
    )
}

fn post() -> axum::http::request::Builder {
    Request::builder()
        .method("POST")
        .uri(MCP_PATH)
        .header(header::HOST, "127.0.0.1:47821")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
}

fn initialize() -> Value {
    json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "claude-code", "version": "2.4.1"}
        }
    })
}

async fn send(
    app: &axum::Router,
    request: Request<Body>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

/// The JSON-RPC message of an SSE or plain JSON body.
fn message(body: &str) -> Value {
    let data = body
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim)
        .find(|data| data.starts_with('{'))
        .unwrap_or(body.trim());
    serde_json::from_str(data).unwrap_or(Value::Null)
}

#[tokio::test]
async fn mcp_is_off_until_it_is_turned_on() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(false);
    let app = app(Some(TOKEN));
    let request = post()
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::from(initialize().to_string()))
        .unwrap();
    let (status, _, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("MCP_OFF"), "{body}");
}

#[tokio::test]
async fn a_host_without_a_token_never_serves_mcp_even_on_loopback() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let app = app(None);
    let request = post().body(Body::from(initialize().to_string())).unwrap();
    let (status, _, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("MCP_NO_TOKEN"), "{body}");
}

#[tokio::test]
async fn a_missing_or_wrong_token_is_refused_with_a_bearer_challenge() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let app = app(Some(TOKEN));
    for authorization in [None, Some("Bearer wrong-token"), Some("Basic abc")] {
        let mut request = post();
        if let Some(value) = authorization {
            request = request.header(header::AUTHORIZATION, value);
        }
        let (status, headers, _) = send(
            &app,
            request.body(Body::from(initialize().to_string())).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{authorization:?}");
        assert_eq!(
            headers.get(header::WWW_AUTHENTICATE).unwrap(),
            "Bearer realm=\"troupe\""
        );
    }
}

#[tokio::test]
async fn a_browser_origin_is_refused_even_with_the_token() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let app = app(Some(TOKEN));
    let request = post()
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::ORIGIN, "https://evil.example")
        .body(Body::from(initialize().to_string()))
        .unwrap();
    let (status, _, _) = send(&app, request).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_client_with_the_token_initializes_lists_the_read_tools_and_calls_one() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let app = app(Some(TOKEN));
    let authorized = || post().header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));

    let (status, headers, body) = send(
        &app,
        authorized()
            .body(Body::from(initialize().to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let init = message(&body);
    assert!(
        init["result"]["instructions"]
            .as_str()
            .is_some_and(|text| text.contains("list_projects")),
        "{init}"
    );
    assert_eq!(
        init["result"]["serverInfo"]["name"], "troupe",
        "AI apps list the server as Troupe: {init}"
    );
    let session = headers
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    let with_session = |builder: axum::http::request::Builder| match &session {
        Some(id) => builder.header("mcp-session-id", id),
        None => builder,
    };
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let (status, _, _) = send(
        &app,
        with_session(authorized())
            .body(Body::from(initialized.to_string()))
            .unwrap(),
    )
    .await;
    assert!(status.is_success(), "{status}");

    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}});
    let (status, _, body) = send(
        &app,
        with_session(authorized())
            .body(Body::from(list.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let tools = message(&body);
    let read_only: std::collections::BTreeMap<&str, bool> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| {
            (
                tool["name"].as_str().unwrap(),
                tool["annotations"]["readOnlyHint"] == true,
            )
        })
        .collect();
    assert_eq!(
        read_only,
        std::collections::BTreeMap::from([
            ("cancel_thread", false),
            ("get_thread_status", true),
            ("list_agents", true),
            ("list_pending_approvals", true),
            ("list_projects", true),
            ("list_threads", true),
            ("read_thread", true),
            ("respond_approval", false),
            ("send_to_thread", false),
            ("start_thread", false),
        ])
    );

    let call = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "list_projects", "arguments": {}}});
    let (status, _, body) = send(
        &app,
        with_session(authorized())
            .body(Body::from(call.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let result = message(&body);
    let text = result["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    let projects: Value = serde_json::from_str(text).unwrap();
    assert_eq!(projects["projects"][0]["projectId"], "p1");
    assert_eq!(projects["projects"][0]["name"], "Troupe");

    let unknown = json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": {"name": "get_thread_status", "arguments": {"thread_id": "missing"}}});
    let (_, _, body) = send(
        &app,
        with_session(authorized())
            .body(Body::from(unknown.to_string()))
            .unwrap(),
    )
    .await;
    let result = message(&body);
    assert_eq!(result["result"]["isError"], true, "{result}");
}

#[test]
fn settings_read_as_off_when_missing_or_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(settings::SETTINGS_FILE);
    assert_eq!(settings::load_for_test(&path), McpSettings::default());
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(settings::load_for_test(&path), McpSettings::default());
    std::fs::write(&path, r#"{"enabled": true}"#).unwrap();
    assert_eq!(
        settings::load_for_test(&path),
        McpSettings {
            enabled: true,
            port: DEFAULT_PORT,
            allow_approvals: false,
        }
    );
}

#[tokio::test]
async fn the_local_listener_falls_back_past_a_taken_port_asks_for_the_token_and_stops() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let dir = tempfile::tempdir().unwrap();
    // Hold a free port so the listener has to move to the next one.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let preferred = taken.local_addr().unwrap().port();
    if preferred > u16::MAX - super::local::PORT_FALLBACKS {
        return;
    }
    let listener = super::local::LocalListener::default();
    let listening = listener
        .start(dir.path(), preferred)
        .await
        .expect("a fallback port is free");
    assert!(listening.fell_back);
    assert_ne!(listening.port, preferred);
    assert!(
        dir.path()
            .join(crate::web::auth::WEB_AUTH_TOKEN_FILE)
            .exists(),
        "the desktop token is created on first use"
    );
    assert_eq!(
        listener.start(dir.path(), preferred).await.unwrap(),
        listening,
        "a second start with the same port keeps the running listener"
    );

    let address = format!("127.0.0.1:{}", listening.port);
    let reply = reqwest::Client::new()
        .post(format!("http://{address}{MCP_PATH}"))
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(&initialize())
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), reqwest::StatusCode::UNAUTHORIZED);

    listener.stop();
    assert!(listener.listening().is_none());
    let mut refused = false;
    for _ in 0..50 {
        if tokio::net::TcpStream::connect(&address).await.is_err() {
            refused = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(refused, "a stopped listener refuses new connections");
    drop(taken);
}

/// Initialize a client on `app` and return a function that calls one tool and
/// gives back its `result`.
async fn call_tool(app: &axum::Router, name: &str, arguments: Value, peer: Option<&str>) -> Value {
    let authorized = || {
        let mut builder = post().header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
        if let Some(peer) = peer {
            builder = builder.extension(axum::extract::ConnectInfo(
                peer.parse::<std::net::SocketAddr>().unwrap(),
            ));
        }
        builder
    };
    let (_, headers, _) = send(
        app,
        authorized()
            .body(Body::from(initialize().to_string()))
            .unwrap(),
    )
    .await;
    let session = headers
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let with_session = |builder: axum::http::request::Builder| match &session {
        Some(id) => builder.header("mcp-session-id", id),
        None => builder,
    };
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    send(
        app,
        with_session(authorized())
            .body(Body::from(initialized.to_string()))
            .unwrap(),
    )
    .await;
    let call = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
        "params": {"name": name, "arguments": arguments}});
    let (_, _, body) = send(
        app,
        with_session(authorized())
            .body(Body::from(call.to_string()))
            .unwrap(),
    )
    .await;
    message(&body)["result"].clone()
}

fn shared_app(flags: crate::web::capabilities::WriteFlags) -> axum::Router {
    let control = control();
    router_with(
        Some(Arc::new(WebAuth::new(WebAuthToken::new(TOKEN).unwrap()))),
        Exposure::Shared(flags),
        Arc::new(move || Some(Arc::clone(&control))),
    )
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn write_tools_follow_the_hosts_remote_write_rules() {
    use crate::web::capabilities::WriteFlags;
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let start = json!({"project_id": "nope", "prompt": "hello"});
    let view_only = WriteFlags {
        allow_remote_writes: false,
        shared_live_writes_denied: false,
    };

    // A remote caller on a host without --allow-remote-writes only reads.
    let shared = shared_app(view_only);
    let result = call_tool(
        &shared,
        "start_thread",
        start.clone(),
        Some("203.0.113.24:5000"),
    )
    .await;
    assert_eq!(result["isError"], true);
    assert!(text(&result).contains("read but not change"), "{result}");

    // A caller whose address the host cannot tell is refused too.
    let result = call_tool(&shared, "cancel_thread", json!({"thread_id": "t"}), None).await;
    assert!(text(&result).contains("read but not change"), "{result}");

    // A loopback caller reaches thread control, which names the bad project.
    let result = call_tool(
        &shared,
        "start_thread",
        start.clone(),
        Some("127.0.0.1:5000"),
    )
    .await;
    assert!(
        text(&result).contains("No project with ID nope"),
        "{result}"
    );

    // Shared-live in view-only mode refuses even loopback.
    let denied = shared_app(WriteFlags {
        allow_remote_writes: true,
        shared_live_writes_denied: true,
    });
    let result = call_tool(
        &denied,
        "send_to_thread",
        json!({"thread_id": "t", "text": "hi"}),
        Some("127.0.0.1:5000"),
    )
    .await;
    assert!(text(&result).contains("read but not change"), "{result}");

    // The desktop's own listener lets its caller write.
    let local = app(Some(TOKEN));
    let result = call_tool(&local, "start_thread", start, None).await;
    assert!(
        text(&result).contains("No project with ID nope"),
        "{result}"
    );
}

#[tokio::test]
async fn approvals_are_answered_only_when_the_user_allowed_it() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    settings::set_approvals_for_test(false);
    let local = app(Some(TOKEN));
    let answer = json!({"request_id": "perm-1", "option_id": "allow"});
    let result = call_tool(&local, "respond_approval", answer.clone(), None).await;
    assert_eq!(result["isError"], true);
    assert!(text(&result).contains("answer it in Troupe"), "{result}");

    settings::set_approvals_for_test(true);
    let result = call_tool(&local, "respond_approval", answer, None).await;
    assert_eq!(result["isError"], true, "no such request: {result}");
    assert!(!text(&result).contains("answer it in Troupe"), "{result}");
    settings::set_approvals_for_test(false);
}

#[tokio::test]
async fn every_tool_call_shows_up_in_the_connected_list() {
    let _switch = SWITCH.lock().await;
    settings::set_enabled_for_test(true);
    let app = app(Some(TOKEN));
    let authorized = || post().header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    let init = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "registry-probe", "version": "0.1"}
        }
    });
    let (_, headers, _) = send(
        &app,
        authorized().body(Body::from(init.to_string())).unwrap(),
    )
    .await;
    let session = headers
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
        .expect("a session-based client gets a session");
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    send(
        &app,
        authorized()
            .header("mcp-session-id", &session)
            .body(Body::from(initialized.to_string()))
            .unwrap(),
    )
    .await;
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "get_thread_status", "arguments": {"thread_id": "missing"}}});
    send(
        &app,
        authorized()
            .header("mcp-session-id", &session)
            .body(Body::from(call.to_string()))
            .unwrap(),
    )
    .await;

    let registry = super::clients::registry();
    let probe = registry
        .clients()
        .into_iter()
        .find(|client| client.name == "registry-probe")
        .expect("the app is listed under the name it sent");
    assert_eq!(probe.version.as_deref(), Some("0.1"));
    assert_eq!(probe.transport, super::clients::Transport::Local);
    assert_eq!(probe.last_tool.as_deref(), Some("get_thread_status"));
    let entry = registry
        .activity()
        .into_iter()
        .find(|entry| entry.client_id == probe.id)
        .expect("the call is in the activity log");
    assert_eq!(entry.thread_id.as_deref(), Some("missing"));
    assert!(!entry.ok, "a refused call is marked as failed");
    registry.forget(&probe.id);
}

#[test]
fn the_bearer_scheme_takes_one_or_more_spaces_and_any_case() {
    let with = |value: &str| {
        Request::builder()
            .header(header::AUTHORIZATION, value)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(super::bearer(&with("Bearer abc")), Some("abc"));
    assert_eq!(super::bearer(&with("bearer   abc")), Some("abc"));
    assert_eq!(super::bearer(&with("Basic abc")), None);
    assert_eq!(super::bearer(&with("Bearer ")), None);
}

#[test]
fn a_saved_port_out_of_range_falls_back_to_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(settings::SETTINGS_FILE);
    std::fs::write(&path, r#"{"enabled": true, "port": 0}"#).unwrap();
    assert_eq!(settings::load_for_test(&path).port, DEFAULT_PORT);
    std::fs::write(&path, r#"{"enabled": true, "port": 65535}"#).unwrap();
    assert_eq!(settings::load_for_test(&path).port, DEFAULT_PORT);
    std::fs::write(&path, r#"{"enabled": true, "port": 50000}"#).unwrap();
    assert_eq!(settings::load_for_test(&path).port, 50000);
}

#[tokio::test]
async fn a_discovery_file_that_cannot_be_written_fails_the_start_and_frees_the_port() {
    let dir = tempfile::tempdir().unwrap();
    // A directory where the file goes makes the final rename fail.
    std::fs::create_dir(super::discovery::path(dir.path())).unwrap();
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let listener = super::local::LocalListener::default();
    let error = listener
        .start(dir.path(), port)
        .await
        .expect_err("the start fails without a discovery file");
    assert!(
        matches!(error, super::local::LocalError::Discovery(_)),
        "{error:?}"
    );
    assert!(listener.listening().is_none());
    // The server task stops on its own; give it a moment to release the port.
    let mut freed = false;
    for _ in 0..50 {
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            freed = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(freed, "port {port} is free again");
}

#[test]
fn the_administrators_off_policy_lets_only_a_direct_loopback_peer_sign_in() {
    use crate::web::host_policy::RemotePolicy;
    let lan: std::net::SocketAddr = "192.168.1.9:5000".parse().unwrap();
    let loopback: std::net::SocketAddr = "127.0.0.1:5000".parse().unwrap();
    for (peer, proxied) in [(lan, false), (loopback, true)] {
        let refused = super::policy_refusal(peer, proxied, RemotePolicy::Off)
            .expect("refused under the off policy");
        assert_eq!(
            refused.status(),
            StatusCode::FORBIDDEN,
            "{peer} proxied={proxied}"
        );
    }
    assert!(
        super::policy_refusal(loopback, false, RemotePolicy::Off).is_none(),
        "a direct loopback peer goes on to the token check"
    );
    assert!(super::policy_refusal(lan, false, RemotePolicy::Unrestricted).is_none());
    assert!(super::policy_refusal(lan, true, RemotePolicy::ViewOnly).is_none());
}
