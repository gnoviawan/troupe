#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The remote listeners switch on and off while the host runs: an agent
//! started before keeps running, and the remote token rotates in place.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::acp::{AcpManager, AgentId};
use crate::web::auth::WEB_AUTH_TOKEN_FILE;
use crate::web::listeners_api::{ListenerParts, Listeners};
use crate::web::project_registry::ProjectRegistry;
use crate::web::sink::WsRelaySink;
use crate::web::store::{StorePolicy, WebStore};

const AGENT: &str = "agent-kept-alive";

fn listeners(dir: &Path, acp: &Arc<AcpManager>) -> Listeners {
    listeners_with_policy(
        dir,
        acp,
        crate::web::host_policy::RemotePolicy::Unrestricted,
    )
}

fn listeners_with_policy(
    dir: &Path,
    acp: &Arc<AcpManager>,
    remote_policy: crate::web::host_policy::RemotePolicy,
) -> Listeners {
    listeners_with_posture(dir, acp, false, remote_policy)
}

fn listener_parts(
    dir: &Path,
    acp: &Arc<AcpManager>,
    allow_remote_writes: bool,
    remote_policy: crate::web::host_policy::RemotePolicy,
) -> ListenerParts {
    ListenerParts {
        acp: Arc::clone(acp),
        pty: crate::web::test_pty_manager(),
        relay: Arc::new(WsRelaySink::new()),
        registry: Arc::new(ProjectRegistry::new()),
        acp_catalog: None,
        acp_install: None,
        store: Arc::new(WebStore::open(dir.join("store.json"), StorePolicy::default()).unwrap()),
        state_dir: dir.to_path_buf(),
        allow_remote_writes,
        remote_policy,
        rune_client: crate::web::assets::rune::RuneClient::Off,
    }
}

fn listeners_with_posture(
    dir: &Path,
    acp: &Arc<AcpManager>,
    allow_remote_writes: bool,
    remote_policy: crate::web::host_policy::RemotePolicy,
) -> Listeners {
    Listeners::with_auth_dir(
        listener_parts(dir, acp, allow_remote_writes, remote_policy),
        dir.to_path_buf(),
    )
}

fn running_agent() -> Arc<AcpManager> {
    let acp = Arc::new(AcpManager::new(vec![]));
    acp.install_test_agent_with_turns(AgentId(AGENT.to_string()), HashSet::new(), vec![], false);
    assert!(acp.list_agents().contains(&AgentId(AGENT.to_string())));
    acp
}

/// `GET /health` on loopback; `None` when nothing answers.
async fn health(port: u16) -> Option<String> {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .ok()?;
    let request =
        format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.ok()?;
    let text = String::from_utf8_lossy(&response).into_owned();
    text.lines().next().map(str::to_string)
}

fn token(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(WEB_AUTH_TOKEN_FILE))
        .unwrap()
        .trim()
        .to_string()
}

fn non_ephemeral_lan_test_port() -> u16 {
    const FIRST_NON_EPHEMERAL_PORT: u16 = 20_000;
    const NON_EPHEMERAL_PORT_COUNT: u32 = 10_000;
    let seed = std::process::id();
    for offset in 0..NON_EPHEMERAL_PORT_COUNT {
        let port = FIRST_NON_EPHEMERAL_PORT
            + (seed.wrapping_add(offset) % NON_EPHEMERAL_PORT_COUNT) as u16;
        if std::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, port)).is_ok() {
            return port;
        }
    }
    panic!("no LAN test port is free");
}

fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

async fn read_frame_matching(
    client: &mut crate::web::ws::harness::raw_client::RawWsClient,
    matches: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    for _ in 0..32 {
        let frame = client
            .read_json_within(Duration::from_secs(5))
            .await
            .expect("websocket frame did not arrive in time")
            .expect("websocket closed before the expected frame");
        if matches(&frame) {
            return frame;
        }
        if frame["type"] == "events" {
            if let Some(event) = frame["events"].as_array().and_then(|events| events.iter().find(|event| matches(event))) {
                return event.clone();
            }
        }
    }
    panic!("expected websocket frame did not arrive");
}

async fn wait_ws_reply(
    client: &mut crate::web::ws::harness::raw_client::RawWsClient,
    id: &str,
) -> serde_json::Value {
    read_frame_matching(client, |frame| frame["id"] == id).await
}

async fn ws_auth_challenge(
    client: &mut crate::web::ws::harness::raw_client::RawWsClient,
) -> serde_json::Value {
    read_frame_matching(client, |frame| frame["type"] == "authChallenge").await["payload"].clone()
}

async fn legacy_ws_authenticate(port: u16, device_id: &str, token: &str) -> serde_json::Value {
    let mut client = crate::web::ws::harness::raw_client::RawWsClient::connect(loopback(port), "/ws").await;
    ws_auth_challenge(&mut client).await;
    client
        .send_text(&serde_json::json!({
            "id":"legacy-auth",
            "type":"authenticate",
            "payload":{
                "protocolVersion":crate::web::ws::WS_PROTOCOL_VERSION,
                "deviceId":device_id,
                "clientInstanceId":"rotation-tab",
                "token":token,
            }
        }).to_string())
        .await
        .unwrap();
    wait_ws_reply(&mut client, "legacy-auth").await
}

async fn legacy_terminal_authenticate(port: u16, device_id: &str, token: &str) -> serde_json::Value {
    let mut client = crate::web::ws::harness::raw_client::RawWsClient::connect(loopback(port), "/terminal/ws").await;
    ws_auth_challenge(&mut client).await;
    client
        .send_text(&serde_json::json!({
            "id":"legacy-auth",
            "type":"authenticate",
            "payload":{
                "protocolVersion":crate::web::ws::WS_PROTOCOL_VERSION,
                "deviceId":device_id,
                "clientInstanceId":"rotation-tab",
                "token":token,
            }
        }).to_string())
        .await
        .unwrap();
    wait_ws_reply(&mut client, "legacy-auth").await
}

async fn http_status(port: u16, path: &str, token: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(loopback(port)).await.unwrap();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8_lossy(&response).lines().next().unwrap().to_string()
}

#[tokio::test]
async fn a_lan_listener_starts_and_stops_while_an_agent_keeps_running() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners(dir.path(), &acp);

    let started = listeners
        .start_lan(non_ephemeral_lan_test_port())
        .await
        .unwrap();
    let port = started.lan.as_ref().expect("the LAN listener runs").port;
    assert!(!started.remote_writes);
    assert!(
        health(port).await.unwrap().contains("200"),
        "the LAN listener serves"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(dir.path().join(WEB_AUTH_TOKEN_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the remote token is owner-only");
    }
    for url in &started.lan.as_ref().unwrap().urls {
        assert!(url.ends_with(&format!("#token={}", token(dir.path()))));
    }

    let stopped = listeners.stop_lan().await;
    assert!(stopped.lan.is_none());
    assert_eq!(health(port).await, None, "the port is unbound");
    assert!(
        acp.list_agents().contains(&AgentId(AGENT.to_string())),
        "stopping the listener leaves the agent running"
    );

    let again = listeners.start_lan(0).await.unwrap();
    assert!(again.lan.is_some(), "the listener starts again");
    listeners.stop_all().await;
    assert!(acp.list_agents().contains(&AgentId(AGENT.to_string())));
}

#[tokio::test]
async fn rotating_the_token_replaces_it_and_keeps_the_lan_listener() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners(dir.path(), &acp);

    let first_port = listeners
        .start_lan(non_ephemeral_lan_test_port())
        .await
        .unwrap()
        .lan
        .unwrap()
        .port;
    let before = token(dir.path());
    let rotated = listeners.rotate_token().await.unwrap();
    let after = token(dir.path());
    assert_ne!(before, after, "a new token");
    let lan = rotated.lan.expect("the listener is back");
    assert_eq!(lan.port, first_port, "on the same port");
    assert!(health(lan.port).await.unwrap().contains("200"));
    assert!(acp.list_agents().contains(&AgentId(AGENT.to_string())));
    listeners.stop_all().await;
}

#[tokio::test]
async fn rotation_invalidates_the_legacy_token_everywhere_but_not_an_enrolled_credential() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners_with_posture(
        dir.path(),
        &acp,
        true,
        crate::web::host_policy::RemotePolicy::Unrestricted,
    );
    let port = listeners.start_lan(0).await.unwrap().lan.unwrap().port;
    let before = token(dir.path());
    assert!(http_status(port, "/projects", &before).await.contains("200"));

    let mut open_legacy = crate::web::ws::harness::raw_client::RawWsClient::connect(loopback(port), "/ws").await;
    ws_auth_challenge(&mut open_legacy).await;
    open_legacy.send_text(&serde_json::json!({
        "id":"open-legacy", "type":"authenticate",
        "payload":{"protocolVersion":crate::web::ws::WS_PROTOCOL_VERSION,
            "deviceId":"open-legacy", "clientInstanceId":"open-tab", "token":before}
    }).to_string()).await.unwrap();
    assert_eq!(wait_ws_reply(&mut open_legacy, "open-legacy").await["ok"], true);
    let ws_before = legacy_ws_authenticate(port, "rotation-legacy-ws", &before).await;
    assert_eq!(ws_before["ok"], true, "legacy /ws token did not authenticate before rotation: {ws_before}");
    let terminal_before = legacy_terminal_authenticate(port, "rotation-legacy-terminal", &before).await;
    assert_eq!(terminal_before["success"], true, "legacy /terminal/ws token did not authenticate before rotation: {terminal_before}");

    let key = crate::web::auth::challenge::TestClientKey::new();
    let mut enrolled_socket = crate::web::ws::harness::raw_client::RawWsClient::connect(loopback(port), "/ws").await;
    let challenge = ws_auth_challenge(&mut enrolled_socket).await;
    let payload = key.payload(&challenge, "token", &before, None);
    enrolled_socket
        .send_text(&serde_json::json!({"id":"enroll","type":"authenticate","payload":payload}).to_string())
        .await
        .unwrap();
    let enrolled = wait_ws_reply(&mut enrolled_socket, "enroll").await;
    assert_eq!(enrolled["ok"], true, "legacy token enrollment refused: {enrolled}");
    let device_id = enrolled["payload"]["device"]["id"].as_str().unwrap().to_string();
    let credential = enrolled["payload"]["credential"].as_str().unwrap().to_string();
    drop(enrolled_socket);

    listeners.rotate_token().await.unwrap();
    let after = token(dir.path());
    assert_ne!(before, after);
    assert!(open_legacy.close_code_within(std::time::Duration::from_secs(5)).await.is_ok(),
        "already authenticated legacy socket survived rotation");
    assert!(http_status(port, "/projects", &before).await.contains("401"), "old HTTP bearer token survived rotation");
    assert!(http_status(port, "/projects", &after).await.contains("200"), "new HTTP bearer token did not authenticate");

    let ws_after = legacy_ws_authenticate(port, "rotation-legacy-ws-after", &before).await;
    assert_eq!(ws_after["ok"], false);
    assert_eq!(ws_after["err"]["code"], "unauthorized", "{ws_after}");
    let terminal_after = legacy_terminal_authenticate(port, "rotation-legacy-terminal-after", &before).await;
    assert_eq!(terminal_after["success"], false);
    assert_eq!(terminal_after["code"], "UNAUTHORIZED", "{terminal_after}");

    let mut credentialed = crate::web::ws::harness::raw_client::RawWsClient::connect(loopback(port), "/ws").await;
    let challenge = ws_auth_challenge(&mut credentialed).await;
    let payload = key.payload(&challenge, "credential", &credential, Some(&device_id));
    credentialed
        .send_text(&serde_json::json!({"id":"credential-auth","type":"authenticate","payload":payload}).to_string())
        .await
        .unwrap();
    let reply = wait_ws_reply(&mut credentialed, "credential-auth").await;
    assert_eq!(reply["ok"], true, "enrolled credential did not survive token rotation: {reply}");
    assert_eq!(reply["payload"]["device"]["id"], device_id);
    listeners.stop_all().await;
}

#[tokio::test]
async fn rotating_with_nothing_running_only_replaces_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners(dir.path(), &acp);
    let status = listeners.rotate_token().await.unwrap();
    assert!(status.lan.is_none() && !status.tunnel_running);
    assert!(!token(dir.path()).is_empty());
}

#[tokio::test]
async fn rotating_the_token_closes_every_preview_session() {
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("page.html");
    std::fs::write(&page, "<p>hi</p>").unwrap();
    let opened = crate::html_preview::registry()
        .open(&page.to_string_lossy(), String::new())
        .unwrap();
    let acp = running_agent();
    let listeners = listeners(dir.path(), &acp);
    listeners.rotate_token().await.unwrap();
    assert!(
        !crate::html_preview::registry().close(&opened.token),
        "the preview URL stops serving once the token rotates"
    );
}

#[tokio::test]
async fn a_stalled_download_cannot_hold_the_lan_listener_open() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners(dir.path(), &acp);
    let port = listeners.start_lan(0).await.unwrap().lan.unwrap().port;

    let big = dir.path().join("big.mp4");
    std::fs::write(&big, vec![7u8; 48 * 1024 * 1024]).unwrap();
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let request = format!(
        "GET /fs/raw?path={} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\n\r\n",
        url::form_urlencoded::byte_serialize(big.to_string_lossy().as_bytes()).collect::<String>(),
        token(dir.path())
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut head = [0u8; 64];
    let read = stream.read(&mut head).await.unwrap();
    assert!(
        String::from_utf8_lossy(&head[..read]).contains("200"),
        "the download started"
    );

    let stopped = tokio::time::timeout(
        crate::web::listeners_api::STOP_BOUND + Duration::from_secs(5),
        listeners.stop_lan(),
    )
    .await
    .expect("the stop does not wait for the stalled reader");
    assert!(stopped.lan.is_none());
    assert!(acp.list_agents().contains(&AgentId(AGENT.to_string())));
    drop(stream);
}

#[tokio::test]
async fn off_blocks_lan_and_tunnel_start_with_the_typed_admin_error() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners_with_policy(
        dir.path(),
        &acp,
        crate::web::host_policy::RemotePolicy::Off,
    );

    let lan = match listeners.start_lan(0).await {
        Err(error) => error,
        Ok(_) => panic!("off policy must refuse the LAN listener"),
    };
    assert!(matches!(
        lan,
        crate::web::listeners_api::RemoteStartError::Policy(_)
    ));
    assert_eq!(lan.code(), "REMOTE_POLICY_OFF");
    assert_eq!(lan.to_string(), "Turned off by your administrator");

    let tunnel = match listeners.start_tunnel(None).await {
        Err(error) => error,
        Ok(_) => panic!("off policy must refuse the tunnel"),
    };
    assert!(matches!(
        tunnel,
        crate::web::listeners_api::RemoteStartError::Policy(_)
    ));
    assert_eq!(tunnel.to_string(), "Turned off by your administrator");
    assert_eq!(serde_json::to_value(crate::web::auth::routes::current(dir.path())).unwrap(), serde_json::json!([]));
}

#[tokio::test]
async fn view_only_forces_read_only_even_with_allow_remote_writes() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners_with_posture(
        dir.path(),
        &acp,
        true,
        crate::web::host_policy::RemotePolicy::ViewOnly,
    );

    let status = listeners.status().await;
    assert!(!status.remote_writes);
}

#[tokio::test]
async fn an_external_tunnel_reports_the_same_url_across_three_start_cycles() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners(dir.path(), &acp);
    let mode = crate::remote::TunnelMode::External {
        url: "https://troupe.example.com".to_string(),
    };

    let first = listeners
        .start_tunnel(Some(mode))
        .await
        .unwrap()
        .tunnel
        .expect("external tunnel URL");
    assert_eq!(
        first, "https://troupe.example.com",
        "external mode returns the bare stable URL; the client composes the token"
    );
    assert!(
        !listeners.tunnel_listener_running_for_test(),
        "external mode spawns no auxiliary loopback listener"
    );
    assert!(
        !dir.path().join(WEB_AUTH_TOKEN_FILE).exists(),
        "external mode does not mint the auxiliary listener token"
    );
    listeners.stop_tunnel().await;

    for _ in 0..2 {
        let again = listeners
            .start_tunnel(None)
            .await
            .unwrap()
            .tunnel
            .expect("persisted external tunnel URL");
        assert_eq!(again, first);
        listeners.stop_tunnel().await;
    }
}

#[tokio::test]
async fn production_listeners_scope_external_routes_to_their_own_state_dirs() {
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let first = Listeners::new(listener_parts(
        first_dir.path(),
        &acp,
        false,
        crate::web::host_policy::RemotePolicy::Unrestricted,
    ));
    let second = Listeners::new(listener_parts(
        second_dir.path(),
        &acp,
        false,
        crate::web::host_policy::RemotePolicy::Unrestricted,
    ));

    first
        .start_tunnel(Some(crate::remote::TunnelMode::External {
            url: "https://first.example.com".to_string(),
        }))
        .await
        .unwrap();
    second
        .start_tunnel(Some(crate::remote::TunnelMode::External {
            url: "https://second.example.com".to_string(),
        }))
        .await
        .unwrap();

    for (dir, device_id, url) in [
        (first_dir.path(), "first-device", "https://first.example.com"),
        (second_dir.path(), "second-device", "https://second.example.com"),
    ] {
        let device = crate::web::auth::challenge::register_signed_test_device(
            dir,
            device_id,
            &format!("{device_id}-credential"),
            crate::web::auth::registry::Approval::Approved,
        );
        let mut challenge =
            crate::web::auth::challenge::Challenge::new(dir.to_path_buf(), "ws").unwrap();
        let payload = device.payload(&challenge.payload());
        let (_, reply) = challenge.authenticate(&payload).unwrap();
        assert_eq!(
            serde_json::to_value(reply.routes).unwrap(),
            serde_json::json!([
                {"url": url, "kind": "custom", "source": "advertised"}
            ])
        );
    }

    first.stop_all().await;
    second.stop_all().await;
}

#[tokio::test(flavor = "current_thread")]
async fn spoofed_request_headers_do_not_enter_advertised_routes() {
    let dir = tempfile::tempdir().unwrap();
    let acp = running_agent();
    let listeners = listeners(dir.path(), &acp);
    let _interfaces = crate::web::auth::routes::override_interfaces_for_test(vec![
        "192.168.1.20".parse().unwrap(),
    ]);
    let status = listeners.start_lan(0).await.unwrap();
    let port = status.lan.unwrap().port;
    let expected = serde_json::json!([
        {"url":format!("http://192.168.1.20:{port}"),"kind":"lan","source":"advertised"}
    ]);
    assert_eq!(
        serde_json::to_value(crate::web::auth::routes::current(dir.path())).unwrap(),
        expected
    );

    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(b"GET /health HTTP/1.1\r\nHost: attacker.example:1234\r\nX-Forwarded-Host: proxy.attacker.example\r\nX-Forwarded-Proto: https\r\nConnection: close\r\n\r\n").await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut response)).await.unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(crate::web::auth::routes::current(dir.path())).unwrap(),
        expected
    );
    listeners.stop_all().await;
    assert_eq!(serde_json::to_value(crate::web::auth::routes::current(dir.path())).unwrap(), serde_json::json!([]));
}
