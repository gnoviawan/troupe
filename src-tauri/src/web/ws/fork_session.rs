//! `fork_session`, and the reopens that may continue a chat in a fresh
//! session (`continueIfMissing` on `resume_session` and `load_session`).

use troupe_protocol::ws::{ChatContinued, ForkSessionPayload, ForkSessionReply};

use super::*;
use crate::acp::agent_session_import::ImportAgentSessionError;
use crate::acp::manager::{
    tagged_reopen_error, ForkAt, ForkError, ForkRequest, NotReopened, ReopenCall,
};
use crate::acp::AgentId;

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

pub(super) async fn handle_fork_session(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    registry: &Arc<ProjectRegistry>,
) -> WsReply {
    let parsed: ForkSessionPayload = match serde_json::from_value(payload.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                format!(
                    "malformed fork_session payload (want agentId, sessionId, afterTurn?): {error}"
                ),
            )
        }
    };
    let project = acp
        .persistence()
        .and_then(|store| store.metadata(&parsed.session_id).ok())
        .and_then(|chat| chat.project_id);
    if let Some(project) = project.filter(|project| registry.is_removing(project)) {
        return WsReply::err(
            id,
            WsErrorCode::ProjectBusy,
            format!("project '{project}' is being removed or archived"),
        );
    }
    let request = ForkRequest {
        agent_id: AgentId(parsed.agent_id),
        session_id: parsed.session_id,
        at: parsed.after_turn.map_or(ForkAt::Whole, ForkAt::AfterTurn),
    };
    // A client that goes away must not leave half a fork behind.
    let (acp, relay) = (acp.clone(), relay.clone());
    let work = tokio::spawn(async move {
        let cleanup = relay.clone();
        let forked = acp
            .fork_chat(request, |gone| async move {
                cleanup.forget_session(&gone).await
            })
            .await?;
        crate::web::watch::publish_chat_history(&relay, &[&forked.metadata.session_id]);
        Ok(forked)
    });
    let forked = work
        .await
        .unwrap_or_else(|error| Err(ForkError::Agent(format!("the fork stopped: {error}"))));
    match forked {
        Ok(forked) => ok_with_payload(
            id,
            &ForkSessionReply {
                session_id: forked.metadata.session_id.clone(),
                session: json!(crate::acp::SessionIndexEntry::from(&forked.metadata)),
                own_account: forked.own_account,
            },
        ),
        Err(ForkError::NotFound) => {
            WsReply::err(id, WsErrorCode::NotFound, "persisted session not found")
        }
        Err(ForkError::Refused(message)) => WsReply::err(id, WsErrorCode::Unsupported, message),
        Err(
            ForkError::Agent(message)
            | ForkError::Import(
                ImportAgentSessionError::UnknownAgent(message)
                | ImportAgentSessionError::Agent(message)
                | ImportAgentSessionError::Live(message),
            ),
        ) => acp_err_to_reply(id, message),
        // The store's own message names paths: it stays in the host log.
        Err(ForkError::Import(
            ImportAgentSessionError::Registration(_) | ImportAgentSessionError::Persistence(_),
        )) => WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "the forked chat could not be saved to the chat history",
        ),
        Err(ForkError::Import(error)) => {
            WsReply::err(id, WsErrorCode::Unsupported, error.to_string())
        }
    }
}

#[cfg(test)]
#[path = "fork_session_tests.rs"]
mod tests;
