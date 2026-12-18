//! Shared `steer_prompt` service: send user input into a session's running
//! turn (`_session/steering`) and record it.
//!
//! Flow: ownership check → `AcpManager::steer_prompt` → on `injected`, a
//! durable `user_steer` record, sequenced and fanned out in the driver's
//! dispatch path before the agent's next update (so it never trails the reply
//! it caused) → durable flush. The
//! agent does not echo steered text, so this record is the only trace of it.
//! A `promptRequired` answer records nothing: the client sends the input as a
//! normal prompt. Ephemeral sessions have no durable history and record
//! nothing. Logs carry session context only, never content.

use std::sync::Arc;

use agent_client_protocol::schema::v1::ContentBlock;
use serde_json::json;
use tracing::{info, warn};

use crate::acp::manager::SteerInjectedHook;
use crate::acp::{AcpManager, AgentId, SessionId, SteerResult};
use crate::web::WsRelaySink;

/// One `steer_prompt` request, already parsed by the carrier.
pub struct SteerRequest {
    pub agent_id: AgentId,
    pub session_id: SessionId,
    pub content: Vec<ContentBlock>,
    /// Client id of this steer, echoed on the `user_steer` record.
    pub steer_id: Option<String>,
}

/// Why a steer was not delivered.
#[derive(Debug)]
pub enum SteerError {
    /// The session does not belong to the supplied live agent.
    NotOwned,
    /// The agent does not advertise steering.
    Unsupported,
    /// The manager or the agent failed the request.
    Failed(String),
}

/// Send `request` into the running turn. On `injected` the `user_steer`
/// record is durable (or its flush failure logged) before this returns.
pub async fn steer_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    request: SteerRequest,
) -> Result<SteerResult, SteerError> {
    let SteerRequest {
        agent_id,
        session_id,
        content,
        steer_id,
    } = request;
    let steer_id = steer_id.filter(|id| !id.is_empty());
    match acp.owns_session(&agent_id, session_id.clone()).await {
        Ok(true) => {}
        Ok(false) => return Err(SteerError::NotOwned),
        Err(error) => return Err(SteerError::Failed(error)),
    }
    let ephemeral = acp
        .is_ephemeral_session(&agent_id, session_id.clone())
        .await
        .map_err(SteerError::Failed)?;
    // Durable `user_steer`, sequenced and fanned out in the driver's dispatch
    // path the moment the agent answers `injected` (before its next update).
    let on_injected: Option<SteerInjectedHook> = (!ephemeral).then(|| {
        let relay = Arc::clone(relay);
        let payload_agent = agent_id.clone();
        let payload_session = session_id.clone();
        let blocks = content.clone();
        Box::new(move |turn_id: Option<String>| {
            relay.record_user_steer(
                &payload_session.0,
                json!({
                    "agentId": payload_agent,
                    "sessionId": payload_session,
                    "turnId": turn_id,
                    "steerId": steer_id,
                    "content": blocks,
                }),
            );
        }) as SteerInjectedHook
    });
    let result = acp
        .steer_prompt(&agent_id, session_id.clone(), content, on_injected)
        .await
        .map_err(|error| {
            if error.starts_with(crate::acp::manager::STEERING_UNSUPPORTED) {
                SteerError::Unsupported
            } else {
                SteerError::Failed(error)
            }
        })?;
    if ephemeral || !matches!(result, SteerResult::Injected { .. }) {
        return Ok(result);
    }
    if relay.flush_prompt_record(&session_id.0).await.is_err() {
        warn!(
            "[steer] failed to flush user_steer for session {}",
            crate::logging::redact_session_id(&session_id.0)
        );
    } else {
        info!(
            "[steer] recorded user_steer for session {}",
            crate::logging::redact_session_id(&session_id.0)
        );
    }
    Ok(result)
}
