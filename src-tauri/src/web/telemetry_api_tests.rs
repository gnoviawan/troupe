use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{header, Request};
use axum::{Extension, Router};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::{telemetry_router, TelemetryRouteState};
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

async fn report_chats_opened(router: Router) -> Value {
    let body = json!({ "client": "rune-web", "latencies_ms": "not a list" });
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
    assert_eq!(report_chats_opened(router()).await["code"], "FORBIDDEN");

    let verified = report_chats_opened(router().layer(Extension(BearerVerified))).await;
    assert_ne!(verified["code"], "FORBIDDEN");
}
