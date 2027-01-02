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

use agent_client_protocol::v1::schema::ContentBlock;
use serde_json::json;
use tracing::{info, warn};

use crate::acp::{AcpManager, AgentId, SessionId, SteerResult};
use crate::web::WsRelaySink;

/// How long a steer waits for the agent's reply while the session's events
/// are held. OpenCode answers in milliseconds.
pub(crate) const STEER_REPLY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// What a steer without a reply answers. The Rune client knows it by this
/// text (`model::acp::steer_late`).
pub(crate) const UNANSWERED: &str = "the agent did not answer the steer";
/// `send_command`'s error when the driver went away with the request.
const DROPPED_REPLY: &str = "agent thread dropped the reply";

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
    /// The agent may have taken the input. A late `injected` is still
    /// recorded.
    Uncertain(String),
}

/// Send `request` into the running turn. On `injected` the `user_steer`
/// record is durable (or its flush failure logged) before this returns. For
/// OpenCode it may wait for the message that streams (`sink/steer_after.rs`).
pub async fn steer_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    request: SteerRequest,
) -> Result<SteerResult, SteerError> {
    steer_within(acp, relay, request, STEER_REPLY_TIMEOUT).await
}

/// The running turn of `chat` took what the person adds.
fn tell_crew(chat: &str, content: &[ContentBlock]) {
    if let Some(crew) = crate::crew::installed() {
        crew.user_adds(chat, content);
    }
    if let Some(rooms) = crate::crew::rooms::installed() {
        rooms.person_adds(chat);
    }
}

pub(crate) async fn steer_within(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    request: SteerRequest,
    wait: std::time::Duration,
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
    let after_message = crate::acp::vendor::opencode::live(&agent_id.0).is_some();
    let record = |turn_id: &Option<String>| {
        json!({
            "agentId": agent_id,
            "sessionId": session_id,
            "turnId": turn_id,
            "steerId": steer_id,
            "content": crate::web::prompt_record::recorded(content.clone()),
        })
    };
    // Hold the session's agent events until the reply is in, so the record
    // is numbered before the text the agent wrote after taking the input
    // (`sink/steer_hold.rs`). Ephemeral sessions have no durable history.
    let hold = (!ephemeral).then(|| relay.hold_for_steer(&session_id.0));
    // Its own task, so the reply is still heard after the wait ran out.
    let mut pending = tokio::spawn({
        let (acp, agent_id, session_id) = (Arc::clone(acp), agent_id.clone(), session_id.clone());
        let content = content.clone();
        async move { acp.steer_prompt(&agent_id, session_id, None, content).await }
    });
    let reply = tokio::time::timeout(wait, &mut pending).await;
    let result = match reply {
        Ok(Ok(Ok(result))) => result,
        Ok(Ok(Err(error))) if error.starts_with(crate::acp::manager::STEERING_UNSUPPORTED) => {
            return Err(SteerError::Unsupported);
        }
        Ok(Ok(Err(error))) if error == DROPPED_REPLY => {
            warn!(
                "[steer] the driver dropped the steering reply for session {}",
                crate::logging::redact_session_id(&session_id.0)
            );
            return Err(SteerError::Uncertain(UNANSWERED.to_string()));
        }
        Ok(Ok(Err(error))) => return Err(SteerError::Failed(error)),
        Ok(Err(_)) => return Err(SteerError::Uncertain(UNANSWERED.to_string())),
        Err(_) => {
            warn!(
                "[steer] no steering reply within {wait:?} for session {}",
                crate::logging::redact_session_id(&session_id.0)
            );
            if !ephemeral {
                let mut late = record(&None);
                let (relay, sid) = (Arc::clone(relay), session_id.0.clone());
                let content = content.clone();
                tokio::spawn(async move {
                    if let Ok(Ok(SteerResult::Injected { turn_id })) = pending.await {
                        tell_crew(&sid, &content);
                        late["turnId"] = json!(turn_id);
                        info!(
                            "[steer] recording a late user_steer for session {}",
                            crate::logging::redact_session_id(&sid)
                        );
                        let hold = relay.hold_for_steer(&sid);
                        if after_message {
                            hold.release_after_message(late);
                        } else {
                            hold.release(Some(late));
                        }
                        let _ = relay.flush_prompt_record(&sid).await;
                    }
                });
            }
            return Err(SteerError::Uncertain(UNANSWERED.to_string()));
        }
    };
    let SteerResult::Injected { turn_id } = &result else {
        return Ok(result);
    };
    tell_crew(&session_id.0, &content);
    let Some(hold) = hold else {
        return Ok(result);
    };
    if after_message {
        hold.release_after_message(record(turn_id));
    } else {
        hold.release(Some(record(turn_id)));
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
