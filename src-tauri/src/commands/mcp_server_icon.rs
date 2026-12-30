//! `mcp_server_icons_resolve` — icons for configured MCP servers, for the
//! Connectors menu and tool-call rows (see [`crate::mcp_server_icon`]).
//! Mirrors `POST /mcp-servers/icons`.

use super::IpcResult;
use crate::mcp_server_icon::{McpServerIconsReply, McpServerIconsRequest};

/// Resolve an icon per server. Every id in the request is in the reply;
/// `null` means "show the letter tile". The shared resolver logs its own
/// boundary events (host only).
#[tauri::command]
pub async fn mcp_server_icons_resolve(
    request: McpServerIconsRequest,
) -> Result<IpcResult<McpServerIconsReply>, String> {
    Ok(IpcResult::success(
        crate::mcp_server_icon::resolve_icons(request).await,
    ))
}
