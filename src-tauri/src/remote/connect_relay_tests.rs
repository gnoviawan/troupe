use std::sync::atomic::AtomicUsize;

use axum::{
    extract::{ws::WebSocketUpgrade, State},
    routing::{get, post},
    Json, Router,
};
use tempfile::TempDir;

use super::budget::{prune_ended_channels, ChannelInbox, RelayOutbox};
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

/// Two base64 steps lie between a request and its frame. The largest one still fits while other
/// frames wait, or saving a large file would close the channel.
#[test]
fn the_largest_request_fits_the_budget_of_its_channel() {
    let (inbox, _rx) = ChannelInbox::new(CHANNEL_IN_BUDGET_BYTES);
    assert!(inbox.try_push("w".repeat(100 * 1024)));
    let twice = troupe_protocol::ws::HTTP_INVOKE_MAX_REQUEST_BYTES.div_ceil(3) * 4;
    let frame = twice.div_ceil(3) * 4 + 1024;
    assert!(inbox.try_push("x".repeat(frame)), "{frame} bytes");
}

#[test]
fn ended_channels_are_pruned_from_the_open_channel_map() {
    // #2844 review: a channel the host closed itself gets no ws_close back from
    // the edge, so its entry must go once its task drops the receiver.
    let mut channels = HashMap::new();
    let (live, _live_rx) = ChannelInbox::new(10);
    let (ended, ended_rx) = ChannelInbox::new(10);
    channels.insert("live".to_string(), live);
    channels.insert("ended".to_string(), ended);
    assert_eq!(prune_ended_channels(&mut channels), 0);
    drop(ended_rx);
    assert_eq!(prune_ended_channels(&mut channels), 1);
    assert!(channels.contains_key("live"));
    assert!(!channels.contains_key("ended"));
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

/// A Connect stand-in whose relay endpoint accepts the host socket and then
/// never reads or writes it, like a relay that lost the socket without
/// closing the TCP connection. Never reading also means it never answers a
/// Ping.
async fn start_silent_relay() -> MockRelay {
    let sessions = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/v1/hosts/heartbeat", post(|| async { Json(serde_json::json!({})) }))
        .route(
            "/v1/relay/{host_id}/host",
            get(
                |ws: WebSocketUpgrade, State(sessions): State<Arc<AtomicUsize>>| async move {
                    ws.on_upgrade(move |socket| async move {
                        sessions.fetch_add(1, Ordering::SeqCst);
                        let _held = socket;
                        std::future::pending::<()>().await;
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

const FAST_KEEPALIVE: RelayKeepalive = RelayKeepalive {
    ping_every: Duration::from_millis(100),
    idle_timeout: Duration::from_millis(400),
};

#[tokio::test]
async fn a_relay_socket_that_goes_silent_is_dropped_and_redialed() {
    let mock = start_silent_relay().await;
    let dir = TempDir::new().unwrap();
    link(dir.path(), &mock.url);
    let lease = ConnectDaemonLease::start_with(
        dir.path(),
        "127.0.0.1:18451".parse().unwrap(),
        Arc::new(ProjectRegistry::new()),
        FAST_KEEPALIVE,
    );
    wait_for_sessions(&mock, 2).await;

    lease.stop().await;
}

#[tokio::test]
async fn a_lost_relay_connection_tells_the_next_dial_which_ip_family_to_avoid() {
    let mock = start_silent_relay().await;
    let dir = TempDir::new().unwrap();
    link(dir.path(), &mock.url);
    let cfg = ConnectConfigFile::load_or_default(dir.path());
    let registry = Arc::new(ProjectRegistry::new());
    let route = DialRoute::default();

    let ended = run_relay_session(dir.path(), &cfg, 18453, &registry, FAST_KEEPALIVE, &route).await;

    assert!(ended.is_err(), "the relay answers nothing");
    assert_eq!(route.lost_on(), Some(ws::IpFamily::V4));
}

#[tokio::test]
async fn a_relay_that_answers_pings_keeps_one_session() {
    let mock = start_mock_relay().await;
    let dir = TempDir::new().unwrap();
    link(dir.path(), &mock.url);
    let lease = ConnectDaemonLease::start_with(
        dir.path(),
        "127.0.0.1:18452".parse().unwrap(),
        Arc::new(ProjectRegistry::new()),
        FAST_KEEPALIVE,
    );
    wait_for_sessions(&mock, 1).await;
    tokio::time::sleep(FAST_KEEPALIVE.idle_timeout * 5).await;
    assert_eq!(mock.sessions.load(Ordering::SeqCst), 1, "an answered ping keeps the session");
    assert!(runtime_for_dir(dir.path()).relay_connected.load(Ordering::Relaxed));

    lease.stop().await;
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

#[tokio::test]
async fn a_relay_channel_without_a_tag_is_closed_before_the_local_socket_opens() {
    // #2844 review: an untagged local socket would spend the loopback and
    // LAN/tunnel budgets, so the bridge closes the channel instead.
    let (port, tags) = start_mock_local_ws(false).await;
    let dir = TempDir::new().unwrap();
    let host = HostIdentity::load_or_create(dir.path(), "Relay test").unwrap();
    let (_inbox, ch_rx) = ChannelInbox::new(1 << 20);
    let (outbox, mut out_rx) = RelayOutbox::new(1 << 20, Duration::from_secs(1));
    // Not a valid channel id, so `relay_channel_tag::header_value` has no tag.
    let untaggable = "chan with spaces".to_owned();
    assert!(crate::remote::relay_channel_tag::header_value(&untaggable).is_none());
    run_e2ee_ws_channel(untaggable, port, "/ws", host, ch_rx, outbox, Duration::from_secs(5)).await;
    let first = tokio::time::timeout(Duration::from_secs(1), out_rx.recv()).await.unwrap().unwrap();
    assert!(matches!(
        serde_json::from_str::<ControlFrame>(&first.item),
        Ok(ControlFrame::WsClose { .. })
    ));
    assert!(tags.lock().unwrap().is_empty(), "the bridge opened an untagged local socket");
}

#[tokio::test]
async fn an_unauthenticated_send_cannot_outlast_the_auth_deadline() {
    // #2844 review: a stalled send no longer keeps the channel past its deadline.
    let deadline = tokio::time::Instant::now() + Duration::from_millis(50);
    let stalled = std::future::pending::<()>();
    let started = std::time::Instant::now();
    assert_eq!(until_authenticated(false, deadline, stalled).await, None);
    assert!(started.elapsed() < Duration::from_secs(2));
    // Before the deadline a send that completes is returned as it is.
    let later = tokio::time::Instant::now() + Duration::from_secs(5);
    assert_eq!(until_authenticated(false, later, async { 7 }).await, Some(7));
    // An authenticated channel is not bounded by a deadline that has passed.
    let passed = tokio::time::Instant::now();
    let slow = async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        true
    };
    assert_eq!(until_authenticated(true, passed, slow).await, Some(true));
}

struct ForgetfulConnect {
    url: String,
    beats: Arc<AtomicUsize>,
    relay_dials: Arc<AtomicUsize>,
    forgot: Arc<std::sync::atomic::AtomicBool>,
}

async fn start_forgetful_connect() -> ForgetfulConnect {
    let beats = Arc::new(AtomicUsize::new(0));
    let relay_dials = Arc::new(AtomicUsize::new(0));
    let forgot = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (b, f, r) = (Arc::clone(&beats), Arc::clone(&forgot), Arc::clone(&relay_dials));
    let app = Router::new()
        .route(
            "/v1/hosts/heartbeat",
            post(move || {
                let (b, f) = (Arc::clone(&b), Arc::clone(&f));
                async move {
                    b.fetch_add(1, Ordering::SeqCst);
                    if f.load(Ordering::SeqCst) {
                        (
                            axum::http::StatusCode::NOT_FOUND,
                            Json(serde_json::json!({ "error": "Host not linked", "code": "HOST_NOT_LINKED" })),
                        )
                    } else {
                        (axum::http::StatusCode::OK, Json(serde_json::json!({})))
                    }
                }
            }),
        )
        .route(
            "/v1/relay/{host_id}/host",
            get(move |ws: WebSocketUpgrade| {
                let r = Arc::clone(&r);
                async move {
                    r.fetch_add(1, Ordering::SeqCst);
                    ws.on_upgrade(|mut socket| async move { while let Some(Ok(_)) = socket.recv().await {} })
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    ForgetfulConnect { url: format!("http://127.0.0.1:{}", addr.port()), beats, relay_dials, forgot }
}

#[tokio::test]
async fn a_host_connect_forgot_is_marked_lost_and_stops_redialing() {
    let connect = start_forgetful_connect().await;
    let dir = TempDir::new().unwrap();
    link(dir.path(), &connect.url);
    let lease = ConnectDaemonLease::start(
        dir.path(),
        "127.0.0.1:18433".parse().unwrap(),
        Arc::new(ProjectRegistry::new()),
    );

    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(connect.beats.load(Ordering::SeqCst), 1, "a lost link waits 30 s before the next beat");
    assert_eq!(connect.relay_dials.load(Ordering::SeqCst), 0, "a lost link never dials the relay");
    let status = crate::remote::connect_service::current_status(dir.path());
    assert!(status.linked);
    assert!(status.link_lost);
    assert!(!status.relay_connected);
    assert_eq!(
        status.last_error.as_deref(),
        Some("Troupe Connect no longer has this computer linked. Link it again.")
    );

    connect.forgot.store(false, Ordering::SeqCst);
    edit_config(dir.path(), |cfg| cfg.host_link_token = Some("thl_relinked".into()));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while connect.relay_dials.load(Ordering::SeqCst) == 0 {
        assert!(tokio::time::Instant::now() < deadline, "relay never dialed after the relink");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let status = crate::remote::connect_service::current_status(dir.path());
    assert!(!status.link_lost);

    lease.stop().await;
}

#[test]
fn lost_link_beats_back_off_to_ten_minutes() {
    let secs: Vec<u64> = (1..=7).map(|n| link_lost_retry_delay(n).as_secs()).collect();
    assert_eq!(secs, vec![30, 60, 120, 300, 600, 600, 600]);
    assert_eq!(link_lost_retry_delay(0).as_secs(), 30);
}

#[test]
fn relay_errors_are_kept_and_only_change_the_record_when_they_differ() {
    let dir = TempDir::new().unwrap();
    record_relay_error(dir.path(), "relay socket closed".into());
    record_relay_error(dir.path(), "relay socket closed".into());
    assert_eq!(
        runtime_for_dir(dir.path()).last_error.lock().as_deref(),
        Some("relay socket closed")
    );
    record_relay_error(dir.path(), "relay socket write failed or timed out".into());
    assert_eq!(
        runtime_for_dir(dir.path()).last_error.lock().as_deref(),
        Some("relay socket write failed or timed out")
    );
}
