//! `POST /mcp-servers/icons` — web-parity route for
//! `mcp_server_icons_resolve` (gh-2533).
//!
//! The body names servers by their non-secret fields only (type, URL host,
//! catalog name, probed `serverInfo`); the shared resolver
//! ([`crate::mcp_server_icon`]) fetches only public addresses, sends no
//! credentials, and never fetches for a server on a local address. Reply is
//! `IpcBody<McpServerIconsReply>`: `{success:true, data:{icons:{id: icon|null}}}`.

use axum::{http::StatusCode, response::IntoResponse, Json};

use crate::mcp_server_icon::{McpServerIconsReply, McpServerIconsRequest};
use crate::web::fs_api::IpcBody;

pub async fn resolve_icons(Json(req): Json<McpServerIconsRequest>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(IpcBody::<McpServerIconsReply>::ok(
            crate::mcp_server_icon::resolve_icons(req).await,
        )),
    )
}
