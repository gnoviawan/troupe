use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{header, Request};
use axum::routing::post;
use axum::{Extension, Router};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::{take_chats_opened, telemetry_router, TelemetryRouteState};
use crate::telemetry::chat_opens;
use crate::telemetry::tests::noticed;
use crate::web::auth::BearerVerified;
use crate::web::capabilities::WriteFlags;

fn router() -> Router {
    telemetry_router(TelemetryRouteState {
        token_gated: true,
        write_flags: WriteFlags {
            allow_remote_writes: false,
            shared_live_writes_denied: false,
        },
    })
    .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5000))))
}

async fn report_chats_opened(router: Router, body: Value) -> Value {
    let request = Request::post("/api/telemetry/chats-opened")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn chat_open_times_need_the_host_token() {
    let malformed = json!({ "client": "rune-web", "latencies_ms": "not a list" });
    let unverified = report_chats_opened(router(), malformed.clone()).await;
    assert_eq!(unverified["code"], "FORBIDDEN");

    let verified = report_chats_opened(router().layer(Extension(BearerVerified)), malformed).await;
    assert_ne!(verified["code"], "FORBIDDEN");
}

#[tokio::test]
async fn a_report_of_chat_open_times_reaches_the_stored_counts() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = Arc::new(noticed(dir.path()));
    let router = Router::new().route(
        "/api/telemetry/chats-opened",
        post(move |report| async move { take_chats_opened(telemetry, report) }),
    );
    let body = json!({
        "client": "rune-desktop", "latencies_ms": [250.0, 450.0], "version": "0.0.9", "os": "macos",
    });
    assert_eq!(report_chats_opened(router, body).await["success"], true);

    // The answer does not wait for the write.
    let file = dir.path().join(chat_opens::FILE);
    let stored = async {
        while !file.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), stored)
        .await
        .expect("the counts are stored");
    let stored: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let usage = &stored["days"][0]["usage"];
    assert_eq!(usage["client"], "rune-desktop");
    assert_eq!(usage["program"]["version"], "0.0.9");
    assert_eq!(usage["opens"], json!([0, 0, 1, 1, 0, 0, 0, 0]));
}
