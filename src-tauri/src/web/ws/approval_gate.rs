//! Refusals for chat controls that would let an agent ask less, sent by a
//! device that may not approve. Switching to a mode that asks as much or
//! more, or back to the one new chats start in, stays open.

use super::dispatch::approve_capability_refusal;
use super::*;
use crate::acp::approval_reach::{mode_asks_less, option_asks_less};
use crate::acp::session_payload::SessionControls;

/// The session's saved controls and the registry id of its agent; empty for
/// an agent that is not running or has no registry id, and for the chat of a
/// crew member set to "Ask me first", which the host moves out of the mode its
/// agent starts in.
async fn chat_state(env: &HandlerEnv, payload: &Value) -> (Option<SessionControls>, String) {
    let agent = payload["agentId"]
        .as_str()
        .and_then(|agent| env.acp.agent_config_id(&crate::acp::AgentId(agent.to_string())))
        .unwrap_or_default();
    let controls = match (env.acp.persistence(), payload["sessionId"].as_str()) {
        (Some(persistence), Some(session)) => persistence.session_controls(session).await,
        _ => None,
    };
    let asks_first = crate::crew::installed()
        .zip(payload["sessionId"].as_str())
        .is_some_and(|(crew, chat)| crew.chat_asks_first(chat));
    (controls, if asks_first { String::new() } else { agent })
}

/// The refusal for a `set_mode` that lets the chat ask less, if any.
pub(super) async fn set_mode_refusal(id: &str, payload: &Value, env: &HandlerEnv) -> Option<WsReply> {
    let refusal = approve_capability_refusal(id, env)?;
    let mode = payload["modeId"].as_str()?;
    let (controls, agent) = chat_state(env, payload).await;
    mode_asks_less(controls.as_ref(), &agent, mode).then_some(refusal)
}

/// The refusal for a `set_config_option` that lets the chat ask less, if any.
pub(super) async fn set_config_option_refusal(
    id: &str,
    payload: &Value,
    env: &HandlerEnv,
) -> Option<WsReply> {
    let refusal = approve_capability_refusal(id, env)?;
    let option = payload["configId"].as_str()?;
    let (controls, agent) = chat_state(env, payload).await;
    option_asks_less(controls.as_ref(), &agent, option, &payload["valueId"]).then_some(refusal)
}
