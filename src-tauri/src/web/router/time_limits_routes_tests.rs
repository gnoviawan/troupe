use super::*;
use crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK;
use crate::acp::manager::{set_time_limit, TimeLimit};
use crate::web::origin::OriginPolicy;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use std::net::SocketAddr;
use tower::ServiceExt;

const LOOPBACK: [u8; 4] = [127, 0, 0, 1];
const LAN: [u8; 4] = [192, 168, 1, 50];

const ENV_NAMES: [&str; 8] = [
    "TROUPE_ACP_TURN_TIMEOUT_SECS",
    "TERMUL_ACP_TURN_TIMEOUT_SECS",
    "TROUPE_ACP_TURN_IDLE_TIMEOUT_SECS",
    "TERMUL_ACP_TURN_IDLE_TIMEOUT_SECS",
    "TROUPE_ACP_SESSION_NEW_TIMEOUT_SECS",
    "TERMUL_ACP_SESSION_NEW_TIMEOUT_SECS",
    "TROUPE_ACP_SESSION_REOPEN_TIMEOUT_SECS",
    "TERMUL_ACP_SESSION_REOPEN_TIMEOUT_SECS",
];

/// No ambient env limits and no saved choices, restored on drop. The caller
/// holds [`TIMEOUT_TEST_LOCK`].
struct CleanLimits(Vec<(&'static str, Option<std::ffi::OsString>)>);

impl CleanLimits {
    fn new() -> Self {
        let saved = ENV_NAMES
            .into_iter()
            .map(|name| {
                let previous = std::env::var_os(name);
                std::env::remove_var(name);
                (name, previous)
            })
            .collect();
        clear();
        Self(saved)
    }
}

impl Drop for CleanLimits {
    fn drop(&mut self) {
        clear();
        for (name, previous) in self.0.drain(..) {
            match previous {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
}

fn clear() {
    for limit in [
        TimeLimit::Turn,
        TimeLimit::TurnIdle,
        TimeLimit::SessionNew,
        TimeLimit::SessionReopen,
    ] {
        set_time_limit(limit, None).expect("clear");
    }
}

fn router(allow_remote_writes: bool, shared_live_writes_denied: bool) -> Router {
    let dir = std::env::temp_dir();
    router_with_static(
        Arc::new(AcpManager::new(vec![])),
        crate::web::test_pty_manager(),
        Arc::new(WsRelaySink::new()),
        Arc::new(crate::web::project_registry::ProjectRegistry::new()),
        &dir,
        allow_remote_writes,
        shared_live_writes_denied,
        None,
        OriginPolicy::default(),
        None,
    )
}

async fn call(app: Router, peer: [u8; 4], method: &str, body: Option<&str>) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method(method)
        .uri("/host/acp-time-limits")
        .header("content-type", "application/json")
        .extension(ConnectInfo(SocketAddr::from((peer, 54321))))
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned())))
        .expect("build request");
    let resp = app.oneshot(request).await.expect("router response");
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.expect("body");
    (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

#[tokio::test]
async fn get_returns_the_four_limits_in_the_ipc_envelope() {
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let _clean = CleanLimits::new();
    let (status, body) = call(router(false, false), LOOPBACK, "GET", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], true);
    assert!(body["data"]["turn"]["secs"].is_null(), "{body}");
    assert_eq!(body["data"]["turn"]["source"], "default");
    assert_eq!(body["data"]["turnIdle"]["source"], "default");
    assert_eq!(body["data"]["sessionNew"]["secs"], 60);
    assert_eq!(body["data"]["sessionReopen"]["secs"], 60);
}

#[tokio::test]
async fn post_applies_a_choice_live_and_null_clears_it() {
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let _clean = CleanLimits::new();
    let app = router(false, false);
    let (status, body) = call(app.clone(), LOOPBACK, "POST", Some(r#"{"limit":"turnIdle","secs":600}"#)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["turnIdle"]["secs"], 600);
    assert_eq!(body["data"]["turnIdle"]["source"], "setting");
    assert_eq!(crate::acp::manager::turn_idle_timeout(), Some(std::time::Duration::from_secs(600)));
    let (_, body) = call(app.clone(), LOOPBACK, "GET", None).await;
    assert_eq!(body["data"]["turnIdle"]["secs"], 600, "a later read sees the saved choice");

    let (status, body) = call(app, LOOPBACK, "POST", Some(r#"{"limit":"turnIdle","secs":null}"#)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["data"]["turnIdle"]["secs"].is_null());
    assert_eq!(body["data"]["turnIdle"]["source"], "default");
}

#[tokio::test]
async fn an_environment_limit_wins_and_the_reply_says_so() {
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let _clean = CleanLimits::new();
    std::env::set_var("TROUPE_ACP_SESSION_NEW_TIMEOUT_SECS", "75");
    let (status, body) = call(
        router(false, false),
        LOOPBACK,
        "POST",
        Some(r#"{"limit":"sessionNew","secs":300}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["sessionNew"]["secs"], 75);
    assert_eq!(body["data"]["sessionNew"]["source"], "env");
}

#[tokio::test]
async fn post_refuses_zero_and_overlong_limits() {
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let _clean = CleanLimits::new();
    for body in [
        r#"{"limit":"sessionReopen","secs":0}"#,
        r#"{"limit":"turn","secs":18446744073709551615}"#,
    ] {
        let (status, reply) = call(router(false, false), LOOPBACK, "POST", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(reply["success"], false);
        assert_eq!(reply["code"], "INVALID_TIME_LIMIT");
    }
    assert!(crate::acp::manager::resolved_turn_timeout().is_none());
}

#[tokio::test]
async fn post_is_refused_for_a_view_only_peer_but_get_is_not() {
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let _clean = CleanLimits::new();
    let body = Some(r#"{"limit":"turn","secs":900}"#);
    // A LAN peer without --allow-remote-writes.
    let (status, reply) = call(router(false, false), LAN, "POST", body).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(reply["code"], "FORBIDDEN");
    // Shared-live view-only denies even loopback.
    let (status, _) = call(router(true, true), LOOPBACK, "POST", body).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(crate::acp::manager::resolved_turn_timeout().is_none(), "a refused write changed nothing");
    // A LAN peer with the opt-in may write; any peer may read.
    let (status, _) = call(router(true, false), LAN, "POST", body).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(router(false, false), LAN, "GET", None).await;
    assert_eq!(status, StatusCode::OK);
}
