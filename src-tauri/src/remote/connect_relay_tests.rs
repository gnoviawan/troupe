use std::sync::atomic::AtomicUsize;

use axum::{
    extract::{ws::WebSocketUpgrade, State},
    routing::{get, post},
    Json, Router,
};
use tempfile::TempDir;

use super::budget::{ChannelInbox, RelayOutbox};
use super::*;
use crate::remote::connect_service::notify_config_changed;

#[tokio::test]
async fn outbox_bounds_queued_bytes_and_keeps_order() {
    let (outbox, mut rx) = RelayOutbox::new(10, Duration::from_millis(50));
    assert!(outbox.send("12345678".into()).await);
    assert!(
        !outbox.send("abcdef".into()).await,
        "a frame past the byte budget must not be queued while the socket is stalled"
    );

    let first = rx.recv().await.unwrap();
    assert_eq!(first.item, "12345678");
    drop(first);
    assert!(outbox.send("abcdef".into()).await);
    assert!(outbox.send("gh".into()).await);
    assert_eq!(rx.recv().await.unwrap().item, "abcdef");
    assert_eq!(rx.recv().await.unwrap().item, "gh");
}

#[tokio::test]
async fn outbox_admits_a_frame_larger_than_the_whole_budget_once_drained() {
    let (outbox, mut rx) = RelayOutbox::new(4, Duration::from_millis(50));
    assert!(outbox.send("0123456789".into()).await);
    assert!(!outbox.send("x".into()).await);
    drop(rx.recv().await.unwrap());
    assert!(outbox.send("x".into()).await);
}

#[test]
fn inbox_refuses_frames_past_its_budget_without_waiting() {
    let (inbox, mut rx) = ChannelInbox::new(10);
    assert!(inbox.try_push("12345678".into()));
    assert!(!inbox.try_push("abcde".into()));

    drop(rx.try_recv().unwrap());
    assert!(inbox.try_push("abcde".into()));
    drop(rx);
    assert!(!inbox.try_push("a".into()), "a closed channel reports failure");
}

struct MockRelay {
    url: String,
    sessions: Arc<AtomicUsize>,
}

async fn start_mock_relay() -> MockRelay {
    let sessions = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/v1/hosts/heartbeat", post(|| async { Json(serde_json::json!({})) }))
        .route(
            "/v1/relay/{host_id}/host",
            get(
                |ws: WebSocketUpgrade, State(sessions): State<Arc<AtomicUsize>>| async move {
                    ws.on_upgrade(move |mut socket| async move {
                        sessions.fetch_add(1, Ordering::SeqCst);
                        while let Some(Ok(_)) = socket.recv().await {}
                    })
                },
            ),
        )
        .with_state(Arc::clone(&sessions));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    MockRelay {
        url: format!("http://127.0.0.1:{}", addr.port()),
        sessions,
    }
}

fn link(dir: &Path, connect_url: &str) {
    let cfg = ConnectConfigFile {
        linked: true,
        connect_url: connect_url.to_string(),
        host_link_token: Some("thl_test".into()),
        ..Default::default()
    };
    cfg.save(dir).unwrap();
}

fn edit_config(dir: &Path, edit: impl FnOnce(&mut ConnectConfigFile)) {
    let mut cfg = ConnectConfigFile::load_or_default(dir);
    edit(&mut cfg);
    cfg.save(dir).unwrap();
    notify_config_changed(dir);
}

async fn wait_for_sessions(mock: &MockRelay, want: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while mock.sessions.load(Ordering::SeqCst) < want {
        assert!(
            tokio::time::Instant::now() < deadline,
            "relay sessions stayed at {} (want {want})",
            mock.sessions.load(Ordering::SeqCst)
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn settings_that_do_not_touch_the_link_keep_the_relay_session() {
    let mock = start_mock_relay().await;
    let dir = TempDir::new().unwrap();
    link(dir.path(), &mock.url);
    let lease = ConnectDaemonLease::start(
        dir.path(),
        "127.0.0.1:18431".parse().unwrap(),
        Arc::new(ProjectRegistry::new()),
    );
    wait_for_sessions(&mock, 1).await;
    let rt = runtime_for_dir(dir.path());

    edit_config(dir.path(), |cfg| cfg.display_name = Some("Renamed host".into()));
    edit_config(dir.path(), |cfg| cfg.e2ee_only = true);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(mock.sessions.load(Ordering::SeqCst), 1, "relay must not reconnect");
    assert!(rt.relay_connected.load(Ordering::Relaxed));

    edit_config(dir.path(), |cfg| cfg.host_link_token = Some("thl_rotated".into()));
    wait_for_sessions(&mock, 2).await;

    lease.stop().await;
}

#[tokio::test]
async fn stopping_the_primary_listener_moves_the_relay_to_the_remaining_one() {
    let mock = start_mock_relay().await;
    let dir = TempDir::new().unwrap();
    link(dir.path(), &mock.url);
    let registry = Arc::new(ProjectRegistry::new());
    let primary = ConnectDaemonLease::start(
        dir.path(),
        "127.0.0.1:18441".parse().unwrap(),
        Arc::clone(&registry),
    );
    let secondary = ConnectDaemonLease::start(
        dir.path(),
        "127.0.0.1:18442".parse().unwrap(),
        Arc::clone(&registry),
    );
    wait_for_sessions(&mock, 1).await;
    let rt = runtime_for_dir(dir.path());
    assert_eq!(rt.local_port.load(Ordering::Relaxed), 18441);

    primary.stop().await;
    assert_eq!(active_daemon_refs_for_test(dir.path()), 1);
    assert_eq!(rt.local_port.load(Ordering::Relaxed), 18442);
    wait_for_sessions(&mock, 2).await;

    secondary.stop().await;
    assert_eq!(active_daemon_refs_for_test(dir.path()), 0);
}

/// A local `/ws` stand-in: records the relay channel tag header and answers
/// `authenticate` with `ok: answer_auth`.
async fn start_mock_local_ws(answer_auth: bool) -> (u16, Arc<std::sync::Mutex<Vec<Option<String>>>>) {
    use axum::extract::ws::Message;
    let tags = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&tags);
    let app = Router::new().route(
        "/ws",
        get(move |ws: WebSocketUpgrade, headers: axum::http::HeaderMap| {
            let seen = Arc::clone(&seen);
            async move {
                seen.lock().unwrap().push(
                    headers
                        .get(crate::remote::relay_channel_tag::RELAY_CHANNEL_HEADER)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned),
                );
                ws.on_upgrade(move |mut socket| async move {
                    while let Some(Ok(msg)) = socket.recv().await {
                        let Message::Text(text) = msg else { continue };
                        let frame: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                        let id = frame["id"].as_str().unwrap_or_default().to_string();
                        let ok = frame["type"] == "authenticate" && answer_auth;
                        let reply = serde_json::json!({"id": id, "ok": ok});
                        if socket.send(Message::Text(reply.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                })
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (port, tags)
}

/// Run one bridged relay channel: complete the E2EE handshake as the remote
/// client, send `client_frames` (plaintext, sealed here), and report whether the
/// host closed the channel within `watch_for`.
async fn bridge_closes_channel(
    answer_auth: bool,
    client_frames: &[&str],
    deadline: Duration,
    watch_for: Duration,
) -> (bool, Option<String>) {
    let (port, tags) = start_mock_local_ws(answer_auth).await;
    let dir = TempDir::new().unwrap();
    let host = HostIdentity::load_or_create(dir.path(), "Relay test").unwrap();
    let (inbox, ch_rx) = ChannelInbox::new(1 << 20);
    let (outbox, mut out_rx) = RelayOutbox::new(1 << 20, Duration::from_secs(1));
    tokio::spawn(run_e2ee_ws_channel(
        "chanT".into(),
        port,
        "/ws",
        host.clone(),
        ch_rx,
        outbox,
        deadline,
    ));

    let first = tokio::time::timeout(Duration::from_secs(5), out_rx.recv()).await.unwrap().unwrap();
    let ControlFrame::WsFrame { data, .. } = serde_json::from_str::<ControlFrame>(&first.item).unwrap() else {
        panic!("expected the e2ee hello, got {}", first.item);
    };
    let hello: crate::remote::e2ee::E2eeHelloFrame = serde_json::from_str(&data).unwrap();
    let (mut client, reply) = crate::remote::e2ee::client_accept_hello(&hello, &host.public_spki).unwrap();
    assert!(inbox.try_push(serde_json::to_string(&reply).unwrap()));
    for frame in client_frames {
        assert!(inbox.try_push(client.seal_text(frame).unwrap()));
    }

    let until = tokio::time::Instant::now() + watch_for;
    let mut closed = false;
    while let Ok(Some(next)) = tokio::time::timeout_at(until, out_rx.recv()).await {
        if matches!(serde_json::from_str::<ControlFrame>(&next.item), Ok(ControlFrame::WsClose { .. })) {
            closed = true;
            break;
        }
    }
    let tag = tags.lock().unwrap().first().cloned().flatten();
    drop(inbox);
    (closed, tag)
}

#[tokio::test]
async fn an_idle_unauthenticated_relay_channel_is_closed_at_its_auth_deadline() {
    // #2844 review: keepalive pings alone never keep a channel past the deadline.
    let (closed, tag) = bridge_closes_channel(
        false,
        &[r#"{"id":"p1","type":"ping","payload":{}}"#],
        Duration::from_secs(1),
        Duration::from_secs(10),
    )
    .await;
    assert!(closed, "an unauthenticated relay channel outlived its auth deadline");
    // The local socket carries the relay tag, so pairing attempts get the relay budget.
    let tag = tag.expect("the bridge tags its local socket");
    assert_eq!(crate::remote::relay_channel_tag::verify(&tag), Some("chanT"));
}

#[tokio::test]
async fn a_refused_authenticate_does_not_stop_the_deadline() {
    let (closed, _) = bridge_closes_channel(
        false,
        &[r#"{"id":"a1","type":"authenticate","payload":{"pairingCode":"wrong"}}"#],
        Duration::from_secs(1),
        Duration::from_secs(10),
    )
    .await;
    assert!(closed);
}

#[tokio::test]
async fn an_authenticated_relay_channel_outlives_the_deadline() {
    let (closed, _) = bridge_closes_channel(
        true,
        &[r#"{"id":"a1","type":"authenticate","payload":{"pairingCode":"right"}}"#],
        Duration::from_secs(1),
        Duration::from_secs(3),
    )
    .await;
    assert!(!closed, "an authenticated relay channel was closed by the auth deadline");
}

#[test]
fn the_production_auth_deadline_is_twenty_seconds() {
    assert_eq!(crate::remote::connect_relay_auth::RELAY_AUTH_DEADLINE, Duration::from_secs(20));
}
