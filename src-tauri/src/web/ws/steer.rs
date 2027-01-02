//! `steer_prompt`: send user input into the session's running turn through
//! the shared steer service (`web::steer_turn`).
//!
//! Reply `{ outcome: "injected" }` when the input joined the turn, or
//! `{ outcome: "promptRequired", reason? }` when no turn was running (the
//! client then sends it as a prompt). An agent without steering answers
//! `unsupported`; a session the agent does not own answers `not_found`; a crew
//! member's chat that is not its personal one answers `not_the_personal_chat`.

use super::*;
use crate::acp::SteerResult;
use crate::web::steer_turn::{steer_turn, SteerError, SteerRequest};
use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use troupe_protocol::ws::{SteerOutcome, SteerPromptPayload, SteerPromptReply};

pub(super) async fn handle_steer_prompt(
    id: String,
    payload: &Value,
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
) -> WsReply {
    let parsed: SteerPromptPayload = match serde_json::from_value(payload.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return WsReply::err(
                id,
                WsErrorCode::Unsupported,
                format!(
                    "malformed steer_prompt payload (want agentId, sessionId, text|content, steerId?): {error}"
                ),
            )
        }
    };
    let content = match steer_content(parsed.text, parsed.content) {
        Ok(content) => content,
        Err(message) => return WsReply::err(id, WsErrorCode::Unsupported, message),
    };
    let request = SteerRequest {
        agent_id: crate::acp::AgentId(parsed.agent_id),
        session_id: crate::acp::SessionId::new(parsed.session_id),
        content,
        steer_id: parsed.steer_id,
    };
    match steer_turn(acp, relay, request).await {
        Ok(result) => ok_with_payload(id, &steer_reply(result)),
        Err(SteerError::NotThePersonalChat) => WsReply::err_with_code(
            id,
            crate::crew::NOT_THE_PERSONAL_CHAT,
            crate::crew::ONLY_THE_HOST_WRITES,
        ),
        Err(SteerError::NotOwned) => WsReply::err(
            id,
            WsErrorCode::NotFound,
            "session does not belong to the supplied live agent",
        ),
        Err(SteerError::Unsupported) => WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "this agent does not take input while it works",
        ),
        Err(SteerError::Failed(error)) => acp_err_to_reply(id, error),
        Err(SteerError::Uncertain(error)) => WsReply::err(id, WsErrorCode::OutcomeUnknown, error),
    }
}

/// The blocks to send: `content` when non-empty, else non-blank `text`.
pub(super) fn steer_content(
    text: Option<String>,
    content: Option<Vec<Value>>,
) -> Result<Vec<ContentBlock>, String> {
    if let Some(blocks) = content.filter(|blocks| !blocks.is_empty()) {
        return serde_json::from_value(Value::Array(blocks))
            .map_err(|error| format!("steer_prompt content is not ACP content: {error}"));
    }
    match text {
        Some(text) if !text.trim().is_empty() => {
            Ok(vec![ContentBlock::Text(TextContent::new(text))])
        }
        _ => Err("steer_prompt requires non-empty `text` or `content`".to_string()),
    }
}

pub(super) fn steer_reply(result: SteerResult) -> SteerPromptReply {
    match result {
        SteerResult::Injected { .. } => SteerPromptReply {
            outcome: SteerOutcome::Injected,
            reason: None,
        },
        SteerResult::PromptRequired { reason } => SteerPromptReply {
            outcome: SteerOutcome::PromptRequired,
            reason,
        },
    }
}
