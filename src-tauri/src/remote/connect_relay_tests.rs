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
