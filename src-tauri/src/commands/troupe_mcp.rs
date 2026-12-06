//! Settings → Troupe MCP Tauri commands. Thin shells over
//! [`crate::web::troupe_mcp::control`]; the `/host/troupe-mcp` routes call
//! the same service, so both transports return identical replies.
//!
//! Only the `main` webview may call them: browser tabs share the app-wide
//! command surface and must never turn Troupe MCP on or let AI answer
//! permission requests.

use tauri::Webview;

use super::IpcResult;
use crate::web::troupe_mcp::control::{self, ControlError, McpStatus, SettingsChange};

fn reply(result: Result<McpStatus, ControlError>) -> IpcResult<McpStatus> {
    match result {
        // The desktop window always runs beside its own local listener.
        Ok(status) => IpcResult::success(McpStatus {
            same_computer: status.local.is_some(),
            ..status
        }),
        Err(error) => IpcResult::error(error.message(), error.code()),
    }
}

fn main_only(webview: &Webview) -> Option<IpcResult<McpStatus>> {
    if webview.label() == "main" {
        return None;
    }
    log::warn!(
        "[Security] troupe MCP command rejected from '{}'",
        webview.label()
    );
    Some(IpcResult::error(
        "Troupe MCP settings can only be changed from the Troupe window.",
        "FORBIDDEN",
    ))
}

#[tauri::command]
pub async fn troupe_mcp_get_status(webview: Webview) -> IpcResult<McpStatus> {
    if let Some(refused) = main_only(&webview) {
        return refused;
    }
    reply(control::status())
}

#[tauri::command]
pub async fn troupe_mcp_update_settings(
    change: SettingsChange,
    webview: Webview,
) -> IpcResult<McpStatus> {
    if let Some(refused) = main_only(&webview) {
        return refused;
    }
    reply(control::apply(change).await)
}

#[tauri::command]
pub async fn troupe_mcp_forget_client(client_id: String, webview: Webview) -> IpcResult<McpStatus> {
    if let Some(refused) = main_only(&webview) {
        return refused;
    }
    reply(control::forget_client(&client_id))
}
