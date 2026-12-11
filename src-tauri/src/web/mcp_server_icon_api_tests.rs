//! `POST /mcp-servers/icons` route: the same `IpcBody<McpServerIconsReply>`
//! envelope the desktop `mcp_server_icons_resolve` command returns as
//! `IpcResult`. Only cases that need no network run here.

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::routing::post;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use tower::ServiceExt;

use super::mcp_server_icon_api::resolve_icons;

async fn post_body(body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let app = axum::Router::new().route("/mcp-servers/icons", post(resolve_icons));
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp-servers/icons")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
    (status, serde_json::from_slice(&bytes).expect("json"))
}

#[tokio::test]
async fn a_local_server_answers_null_without_fetching() {
    let (status, body) = post_body(serde_json::json!({
        "servers": [
            { "id": "paper", "type": "http", "url": "http://127.0.0.1:29979/mcp",
              "headers": [{ "name": "Authorization", "value": "Bearer x" }] },
            { "id": "helipod-local", "type": "sse", "url": "http://localhost:3845/sse" }
        ]
    }))
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        serde_json::json!({
            "success": true,
            "data": { "icons": { "paper": null, "helipod-local": null } }
        })
    );
}

#[tokio::test]
async fn an_inline_declared_icon_is_returned_as_its_sniffed_type() {
    let png = B64.encode(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    let (_, body) = post_body(serde_json::json!({
        "theme": "light",
        "servers": [{
            "id": "wonder",
            "command": "wonder-mcp",
            "serverInfo": { "icons": [{ "src": format!("data:image/svg+xml;base64,{png}") }] }
        }]
    }))
    .await;
    assert_eq!(
        body["data"]["icons"]["wonder"],
        serde_json::json!({ "dataUri": format!("data:image/png;base64,{png}"), "source": "declared" })
    );
}
