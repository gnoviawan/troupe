//! `cancel_agent_auth`: stop the `authenticate_agent` that waits on an agent.

use super::*;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CancelAgentAuthPayload {
    agent_id: crate::acp::AgentId,
}

/// `{agentId}` → `{cancelled}`. The waiting `authenticate_agent` then fails
/// with `AUTHENTICATE_CANCELLED`.
pub(super) fn handle_cancel_agent_auth(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
) -> WsReply {
    let parsed: CancelAgentAuthPayload = match serde_json::from_value(payload.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return WsReply::err_with_code(
                id,
                "VALIDATION_ERROR",
                format!("malformed cancel_agent_auth payload (want agentId): {error}"),
            );
        }
    };
    let cancelled = acp.cancel_authenticate(&parsed.agent_id);
    WsReply::ok(id, Some(json!({ "cancelled": cancelled })))
}

/// Called before a `kill_agent` queues behind the requests of its agent.
pub(super) fn before_kill(payload: &Value, acp: &AcpManager) {
    if let Some(agent_id) = payload.get("agentId").and_then(Value::as_str) {
        acp.cancel_authenticate_before_kill(&crate::acp::AgentId(agent_id.to_string()));
    }
}

/// The code a failed `authenticate_agent` answers with.
pub(super) fn failure_code(error: &str) -> &'static str {
    if error == crate::acp::manager::AUTH_CANCELLED {
        "AUTHENTICATE_CANCELLED"
    } else {
        "AUTHENTICATE_FAILED"
    }
}
