//! Host-side helpers to drive a persisted chat with no client connected:
//! open a chat on a new agent, find the live agent that holds a chat, and
//! start a text turn on it. Shared by worker chats (`start_chat` /
//! `send_to_chat`), the external thread control service behind Troupe MCP
//! and crew member chats.

use std::sync::Arc;

use agent_client_protocol::v1::schema::{ContentBlock, McpServer, TextContent};

use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::manager::{NewSessionOutcome, SessionCreationContext};
use crate::acp::{AcpManager, SpawnScope};
use crate::logging::redact_session_id;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnError, PromptTurnRequest,
    TurnOrigin,
};
use crate::web::WsRelaySink;

mod reopen;
pub(crate) use reopen::{owner_for_send, owner_in_move, RecoverError};

/// A chat the host opened on a new agent.
pub(crate) struct OpenedChat {
    pub(crate) agent_id: AgentId,
    pub(crate) created: NewSessionOutcome,
}

/// Why the host could not open a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OpenChatError {
    /// The agent did not start.
    Spawn(String),
    /// The agent started but did not open the chat; it was stopped.
    Session(String),
}

/// Start an agent from `config` and open a chat in `cwd` on it. When the
/// chat does not open, the agent is stopped. `log_tag` is the caller's log
/// prefix, e.g. `thread-control`.
pub(crate) async fn open_host_chat(
    acp: &AcpManager,
    config: AgentConfig,
    scope: SpawnScope,
    cwd: String,
    mcp_servers: Vec<McpServer>,
    context: SessionCreationContext,
    log_tag: &'static str,
) -> Result<OpenedChat, OpenChatError> {
    open_host_chat_resolving(acp, config, scope, cwd, |_| mcp_servers, context, log_tag).await
}

/// Resolve host-selected apps after spawning, so unsupported transports can
/// be skipped using the agent's advertised capabilities before session/new.
pub(crate) async fn open_host_chat_resolving(
    acp: &AcpManager,
    config: AgentConfig,
    scope: SpawnScope,
    cwd: String,
    resolve_mcp: impl FnOnce(&AgentId) -> Vec<McpServer>,
    context: SessionCreationContext,
    log_tag: &'static str,
) -> Result<OpenedChat, OpenChatError> {
    let agent_name = config.name.clone();
    let agent_id = acp
        .spawn_with_command_id(config, None, scope)
        .await
        .map_err(|error| {
            log::warn!("[{log_tag}] the agent {agent_name} did not start: {error}");
            OpenChatError::Spawn(error)
        })?
        .agent_id;
    let mcp_servers = resolve_mcp(&agent_id);
    match acp
        .new_session_with_context(&agent_id, cwd, mcp_servers, context)
        .await
    {
        Ok(created) => Ok(OpenedChat { agent_id, created }),
        Err(error) => {
            log::warn!("[{log_tag}] the agent {agent_id} did not open a chat");
            let _ = acp.kill(&agent_id).await;
            Err(OpenChatError::Session(error))
        }
    }
}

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

/// Stands before a text for a crew member that would be a command of its
/// agent. Another AI wrote it, and a command such as one that adds a plugin
/// runs without the question the member has to ask.
const FROM_A_CHAT: &str = "Another chat sent this:";

/// Start a turn of `text` on `session_id` and return once the agent accepted
/// it. The turn finishes in the background. When `agent_id` lost the chat, it is
/// opened again once: the agent stopped since it was found, or was closed
/// because the member it works for has other apps or another sign-in.
/// `turn_prefix` names the turn id (`<prefix>-<uuid>`); `log_tag` is the
/// caller's log prefix, e.g. `worker-chats`.
pub(crate) async fn start_text_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    agent_id: &AgentId,
    session_id: &SessionId,
    text: String,
    turn_prefix: &str,
    log_tag: &'static str,
) -> Result<(), PromptTurnError> {
    let sent = match crate::crew::installed().and_then(|crew| crew.member_of_chat(&session_id.0)) {
        Some(_)
            if text.trim_start().starts_with('/')
                || crate::acp::vendor::opencode::may_hide_a_command(&text) =>
        {
            format!("{FROM_A_CHAT}\n{text}")
        }
        _ => text.clone(),
    };
    let sent = vec![ContentBlock::Text(TextContent::new(sent))];
    let blocks = vec![ContentBlock::Text(TextContent::new(text))];
    let turn_id = format!("{turn_prefix}-{}", uuid::Uuid::new_v4());
    let chat = redact_session_id(&session_id.0);
    let mut agent_id = agent_id.clone();
    let mut lost_agent = false;
    let accepted = loop {
        let request = PromptTurnRequest {
            agent_id: agent_id.clone(),
            session_id: session_id.clone(),
            content: sent.clone(),
            record_content: blocks.clone(),
            turn_id: Some(turn_id.clone()),
            origin: TurnOrigin::Host,
        };
        match accept_prompt_turn(acp, relay, request).await {
            Err(PromptTurnError::NotOwned) if !lost_agent => lost_agent = true,
            answer => break answer,
        }
        match owner_for_send(acp, session_id).await {
            Ok(agent) => agent_id = agent,
            Err(_) => break Err(PromptTurnError::NotOwned),
        }
    };
    match accepted {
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
        PromptTurnError::NotOwned
        | PromptTurnError::Paused(_)
        | PromptTurnError::Ended(_)
        | PromptTurnError::CannotAsk(_)
        | PromptTurnError::Stopped => false,
    }
}
