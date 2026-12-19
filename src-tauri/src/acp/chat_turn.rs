//! Host-side helpers to drive a persisted chat with no client connected:
//! find the live agent that holds it, and start a text turn on it. Shared by
//! worker chats (`start_chat` / `send_to_chat`) and the external thread
//! control service behind Troupe MCP.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use crate::acp::config::{AgentId, SessionId};
use crate::acp::AcpManager;
use crate::logging::redact_session_id;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnError, PromptTurnRequest,
};
use crate::web::WsRelaySink;

mod reopen;
pub(crate) use reopen::owner_for_send;

/// The live agent that holds `chat`, if any.
pub(crate) async fn live_owner(acp: &AcpManager, chat: &SessionId) -> Option<AgentId> {
    for agent in acp.list_agents() {
        if acp
            .owns_session(&agent, chat.clone())
            .await
            .unwrap_or(false)
        {
            return Some(agent);
        }
    }
    None
}

/// Start a turn of `text` on `session_id` and return once the agent accepted
/// it. The turn finishes in the background. `turn_prefix` names the turn id
/// (`<prefix>-<uuid>`); `log_tag` is the caller's log prefix, e.g.
/// `worker-chats`.
pub(crate) async fn start_text_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    agent_id: &AgentId,
    session_id: &SessionId,
    text: String,
    turn_prefix: &str,
    log_tag: &'static str,
) -> Result<(), PromptTurnError> {
    let blocks = vec![ContentBlock::Text(TextContent::new(text))];
    let request = PromptTurnRequest {
        agent_id: agent_id.clone(),
        session_id: session_id.clone(),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some(format!("{turn_prefix}-{}", uuid::Uuid::new_v4())),
    };
    let chat = redact_session_id(&session_id.0);
    match accept_prompt_turn(acp, relay, request).await {
        Ok(PromptAdmission::Running(running)) => {
            let acp = Arc::clone(acp);
            tokio::spawn(async move {
                match complete_prompt_turn(&acp, running).await {
                    Ok(reason) => log::info!("[{log_tag}] chat {chat} turn ended ({reason:?})"),
                    Err(_) => log::warn!("[{log_tag}] the turn of chat {chat} failed"),
                }
            });
            Ok(())
        }
        Ok(PromptAdmission::Receipt(_)) => Ok(()),
        Err(error) => {
            log::warn!(
                "[{log_tag}] chat {chat} refused a message ({})",
                error.kind()
            );
            Err(error)
        }
    }
}

/// Whether a refused turn means the chat is still answering its last one.
pub(crate) fn is_busy(error: &PromptTurnError) -> bool {
    match error {
        PromptTurnError::Busy { .. } => true,
        PromptTurnError::Failed(reason) => reason.starts_with("ACP_TURN_IN_PROGRESS"),
        PromptTurnError::NotOwned => false,
    }
}
