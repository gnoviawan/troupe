//! Refusals for chat controls that would let an agent ask less, sent by a
//! device that may not approve. Switching to a mode that asks as much or
//! more, or back to the one new chats start in, stays open.

use super::dispatch::approve_capability_refusal;
use super::*;
use crate::acp::approval_reach::{mode_asks_less, option_asks_less, start_baseline, ASKS};
use crate::acp::session_payload::SessionControls;

/// What a switch is measured against.
struct ChatState {
    controls: Option<SessionControls>,
    /// The registry id of the agent; empty when it is not running or has none.
    agent: String,
    /// How far the chat acts unasked anyway: as its agent starts, or as the
    /// host sets it for a crew member, or for a sub-agent, that asks first.
    start: u8,
}

async fn chat_state(env: &HandlerEnv, payload: &Value) -> ChatState {
    let agent = payload["agentId"]
        .as_str()
        .and_then(|agent| {
            let agent = crate::acp::AgentId(agent.to_string());
            let known = env.acp.opencode_kind(&agent).map(str::to_string);
            known.or_else(|| env.acp.agent_config_id(&agent))
        })
        .unwrap_or_default();
    let controls = match (env.acp.persistence(), payload["sessionId"].as_str()) {
        (Some(persistence), Some(session)) => persistence.session_controls(session).await,
        _ => None,
    };
    let member = crate::crew::installed()
        .zip(payload["sessionId"].as_str())
        .and_then(|(crew, chat)| crew.asking_chat_reach(chat));
    let sub_agent = || {
        let engine = crate::acp::orchestrator::installed()?;
        let asks = engine.child_asks_first(payload["sessionId"].as_str()?);
        asks.then_some(ASKS)
    };
    let start = member.or_else(sub_agent).unwrap_or_else(|| start_baseline(&agent));
    ChatState { controls, agent, start }
}

/// The refusal for a `set_mode` that lets the chat ask less, if any.
pub(super) async fn set_mode_refusal(id: &str, payload: &Value, env: &HandlerEnv) -> Option<WsReply> {
    let refusal = approve_capability_refusal(id, env)?;
    let mode = payload["modeId"].as_str()?;
    let chat = chat_state(env, payload).await;
    mode_asks_less(chat.controls.as_ref(), &chat.agent, chat.start, mode).then_some(refusal)
}

/// The refusal for a `set_config_option` that lets the chat ask less, if any.
pub(super) async fn set_config_option_refusal(
    id: &str,
    payload: &Value,
    env: &HandlerEnv,
) -> Option<WsReply> {
    let refusal = approve_capability_refusal(id, env)?;
    let option = payload["configId"].as_str()?;
    let chat = chat_state(env, payload).await;
    let value = &payload["valueId"];
    option_asks_less(chat.controls.as_ref(), &chat.agent, chat.start, option, value).then_some(refusal)
}
