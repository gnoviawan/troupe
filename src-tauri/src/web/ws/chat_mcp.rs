//! A chat's saved MCP server list over `/ws`: `get_chat_mcp_servers` reads
//! it, `set_chat_mcp_servers` replaces it. The list holds ids of entries of
//! the host's MCP server list, never configs (see `acp::manager::chat_mcp`).
//! A new list applies on the chat's next launch or reopen.

use crate::acp::manager::ChatMcpError;
use crate::acp::session_persistence::MAX_CHAT_MCP_SERVER_IDS;

use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GetChatMcpPayload {
    session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetChatMcpPayload {
    session_id: String,
    /// Required; `null` forgets the list: the chat then opens as before,
    /// with the servers its client sends. An omitted field is refused, so a
    /// client with no selection cannot clear the saved one by accident.
    #[serde(deserialize_with = "present")]
    server_ids: Option<Vec<String>>,
}

/// Reads `serverIds` as given. Used through `deserialize_with`, which makes
/// serde refuse a payload without the field instead of reading `None`.
fn present<'de, D>(deserializer: D) -> std::result::Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<Vec<String>>::deserialize(deserializer)
}

fn view(session_id: &str, server_ids: Option<Vec<String>>) -> Value {
    json!({
        "sessionId": session_id,
        "serverIds": server_ids,
        "maxServers": MAX_CHAT_MCP_SERVER_IDS,
    })
}

fn invalid(id: String, message: impl Into<String>) -> WsReply {
    WsReply::err_with_code(id, "VALIDATION_ERROR", message)
}

/// `get_chat_mcp_servers` `{ sessionId }` → `{ sessionId, serverIds,
/// maxServers }`; `serverIds` is `null` when the chat has no saved list.
pub(super) fn handle_get_chat_mcp_servers(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
) -> WsReply {
    let parsed: GetChatMcpPayload = match serde_json::from_value(payload.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return invalid(
                id,
                format!("malformed get_chat_mcp_servers payload (want sessionId): {error}"),
            );
        }
    };
    match acp.chat_mcp_server_ids(&parsed.session_id) {
        Ok(ids) => WsReply::ok(id, Some(view(&parsed.session_id, ids))),
        Err(error) => refused(id, error),
    }
}

fn refused(id: String, error: ChatMcpError) -> WsReply {
    match error {
        ChatMcpError::Invalid(message) => invalid(id, message),
        ChatMcpError::NotFound => WsReply::err(id, WsErrorCode::NotFound, "no such chat"),
        ChatMcpError::Unavailable => WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "persisted history is unavailable",
        ),
        ChatMcpError::Failed(message) => {
            warn!("chat MCP list: the record was not saved: {message}");
            WsReply::err_with_code(id, "CHAT_MCP_WRITE_FAILED", "the list was not saved")
        }
    }
}

/// `set_chat_mcp_servers` `{ sessionId, serverIds }` → the new view.
pub(super) async fn handle_set_chat_mcp_servers(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
) -> WsReply {
    let parsed: SetChatMcpPayload = match serde_json::from_value(payload.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return invalid(
                id,
                format!(
                    "malformed set_chat_mcp_servers payload (want sessionId, serverIds): {error}"
                ),
            );
        }
    };
    match acp
        .set_chat_mcp_server_ids(&parsed.session_id, parsed.server_ids)
        .await
    {
        Ok(ids) => {
            info!(
                session_id = %crate::logging::redact_session_id(&parsed.session_id),
                count = ids.as_ref().map(Vec::len),
                "set_chat_mcp_servers: list saved"
            );
            WsReply::ok(id, Some(view(&parsed.session_id, ids)))
        }
        Err(error) => refused(id, error),
    }
}

#[cfg(test)]
#[path = "chat_mcp_tests.rs"]
mod tests;
