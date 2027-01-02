//! Reopens Codex refuses, and those that may continue a chat in a fresh
//! session (`continueIfMissing` on `resume_session` and `load_session`).

use troupe_protocol::ws::ChatContinued;

use super::*;
use crate::acp::manager::{tagged_reopen_error, NotReopened, ReopenCall};

/// The reply to a reopen that Codex refused for a reason the client can act on.
pub(super) fn reopen_refusal(id: &str, error: &str) -> Option<WsReply> {
    let (code, message) = tagged_reopen_error(error)?;
    Some(WsReply::err_with_code(id, code, message))
}

fn continued_reply(id: String, new_session_id: String, config_id: String) -> WsReply {
    // A success: the ledger keeps its payload for a resend.
    let next = ChatContinued {
        new_session_id,
        config_id,
    };
    WsReply::ok(id, Some(json!({ "continuedIn": next })))
}

/// Whether the client follows a chat into another session.
pub(super) fn may_continue(payload: &Value) -> bool {
    payload["continueIfMissing"] == true
}

pub(super) async fn handle_reopen_or_continue(
    id: String,
    kind: &str,
    payload: &Value,
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
) -> WsReply {
    let parsed: LoadResumeSessionPayload = match serde_json::from_value(payload.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                format!("malformed {kind} payload (want agentId, sessionId, cwd): {error}"),
            )
        }
    };
    let cwd = match super::lifecycle::cwd_for_reopen(acp, &parsed.session_id.0, &parsed.cwd).await {
        Ok(cwd) => cwd,
        Err(message) => return WsReply::err(id, WsErrorCode::Unsupported, message),
    };
    let load = kind == "load_session";
    let source = parsed.session_id.0.clone();
    let call = ReopenCall {
        load,
        agent_id: parsed.agent_id,
        session_id: parsed.session_id,
        cwd,
        additional_directories: parsed.additional_directories,
        mcp_servers: parsed.mcp_servers,
    };
    match acp.reopen_or_continue(call).await {
        Ok(outcome) if load => ok_with_payload(id, &outcome),
        Ok(outcome) => resume_ok_payload(id, &outcome),
        Err(NotReopened::Failed(error)) => acp_err_to_reply(id, error),
        Err(NotReopened::Continued(next)) => {
            crate::web::watch::publish_chat_history(relay, &[&source, &next.session_id]);
            continued_reply(id, next.session_id, next.config_id)
        }
    }
}

#[cfg(test)]
#[path = "codex_reopen_tests.rs"]
mod tests;
