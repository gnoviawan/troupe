//! Refusals for chat controls that would let an agent ask less, sent by a
//! device that may not approve. Switching to a mode that asks as much or
//! more stays open.

use super::dispatch::approve_capability_refusal;
use super::*;
use crate::acp::approval_reach::{current_mode_reach, mode_reach, option_asks_less, ASKS};
use crate::acp::session_payload::SessionControls;

async fn session_controls(env: &HandlerEnv, payload: &Value) -> Option<SessionControls> {
    let session = payload["sessionId"].as_str()?;
    env.acp.persistence()?.session_controls(session).await
}

/// The refusal for a `set_mode` that raises the chat's mode, if any.
pub(super) async fn set_mode_refusal(id: &str, payload: &Value, env: &HandlerEnv) -> Option<WsReply> {
    let refusal = approve_capability_refusal(id, env)?;
    let wanted = mode_reach(payload["modeId"].as_str()?);
    if wanted == ASKS {
        return None;
    }
    let controls = session_controls(env, payload).await;
    (wanted > current_mode_reach(controls.as_ref())).then_some(refusal)
}

/// The refusal for a `set_config_option` that raises the chat's mode or
/// another approval option, if any.
pub(super) async fn set_config_option_refusal(
    id: &str,
    payload: &Value,
    env: &HandlerEnv,
) -> Option<WsReply> {
    let refusal = approve_capability_refusal(id, env)?;
    let option = payload["configId"].as_str()?;
    let controls = session_controls(env, payload).await;
    option_asks_less(controls.as_ref(), option, &payload["valueId"]).then_some(refusal)
}

#[cfg(test)]
#[path = "approval_gate_tests.rs"]
mod tests;
