//! Shared `steer_prompt` service: send user input into a session's running
//! turn (`_session/steering`) and record it.
//!
//! Flow: ownership check → hold the session's agent events → `AcpManager::
//! steer_prompt` → on `injected`, a durable `user_steer` record, then the held
//! events (so it never trails the reply it caused) → durable flush. Any other
//! outcome releases the held events without a record. The
//! agent does not echo steered text, so this record is the only trace of it.
//! A `promptRequired` answer records nothing: the client sends the input as a
//! normal prompt. Ephemeral sessions have no durable history and record
//! nothing. Logs carry session context only, never content.

use std::sync::Arc;

use agent_client_protocol::schema::v1::ContentBlock;
use serde_json::json;
use tracing::{info, warn};

use crate::acp::{AcpManager, AgentId, SessionId, SteerResult};
use crate::web::WsRelaySink;

/// How long a steer waits for the agent's reply while the session's events
/// are held. OpenCode answers in milliseconds.
pub(crate) const STEER_REPLY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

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
    /// A crew member works for a group in this chat, and only the host writes
    /// there.
    NotThePersonalChat,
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
    if crate::crew::is_place_chat(&session_id.0) {
        info!(
            "[steer] refused: the host keeps crew chat {}",
            crate::logging::redact_session_id(&session_id.0)
        );
        return Err(SteerError::NotThePersonalChat);
    }
    match acp.owns_session(&agent_id, session_id.clone()).await {
        Ok(true) => {}
        Ok(false) => return Err(SteerError::NotOwned),
        Err(error) => return Err(SteerError::Failed(error)),
    }
    let ephemeral = acp
        .is_ephemeral_session(&agent_id, session_id.clone())
        .await
        .map_err(SteerError::Failed)?;
    // Hold the session's agent events until the reply is in, so the record
    // is numbered before the text the agent wrote after taking the input
    // (`sink/steer_hold.rs`). Ephemeral sessions have no durable history.
    let hold = (!ephemeral).then(|| relay.hold_for_steer(&session_id.0));
    let reply = tokio::time::timeout(
        STEER_REPLY_TIMEOUT,
        acp.steer_prompt(&agent_id, session_id.clone(), None, content.clone()),
    )
    .await;
    let result = match reply {
        Ok(Ok(result)) => result,
        Ok(Err(error)) if error.starts_with(crate::acp::manager::STEERING_UNSUPPORTED) => {
            return Err(SteerError::Unsupported);
        }
        Ok(Err(error)) => return Err(SteerError::Failed(error)),
        Err(_) => {
            warn!(
                "[steer] no steering reply within {STEER_REPLY_TIMEOUT:?} for session {}",
                crate::logging::redact_session_id(&session_id.0)
            );
            return Err(SteerError::Failed(
                "the agent did not answer the steer".to_string(),
            ));
        }
    };
    let SteerResult::Injected { turn_id } = &result else {
        return Ok(result);
    };
    if let Some(crew) = crate::crew::installed() {
        crew.user_adds(&session_id.0, &content);
    }
    if let Some(rooms) = crate::crew::rooms::installed() {
        rooms.person_adds(&session_id.0);
    }
    let Some(hold) = hold else {
        return Ok(result);
    };
    hold.release(Some(json!({
        "agentId": agent_id,
        "sessionId": session_id,
        "turnId": turn_id,
        "steerId": steer_id,
        "content": content,
    })));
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
