//! A queued prompt steered into the running turn: the `steer_prompt` command
//! an [`model::acp::Effect::SteerPrompt`] asks for, and its reply back to the
//! model (`acpSteerPrompt` + the outcome handling in `prompt-steer.ts`).

use model::log_ids::redact_session_id;
use model::acp::Event;
use model::acp::steer::{SteerOutcome, SteerSettled};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsErrorCode, WsRequestType};

use crate::State;
use crate::sync::Pending;

impl State {
    pub(crate) fn steer_prompt(&mut self, agent_id: String, session_id: String, blocks: Vec<Value>, steer_id: String) {
        log::info!("[chat] steer a queued prompt into {session_id}", session_id = redact_session_id(&session_id));
        self.command(
            WsRequestType::SteerPrompt,
            json!({ "agentId": agent_id, "sessionId": session_id, "content": blocks, "steerId": &steer_id }),
            Pending::Steer(session_id, steer_id.clone()),
        );
    }

    pub(crate) fn steer_settled(
        &mut self,
        session_id: String,
        steer_id: String,
        result: Result<Option<Value>, WsError>,
    ) {
        let outcome = steer_outcome(result);
        if let SteerOutcome::Failed { message } = &outcome {
            log::warn!("[chat] the steer into {session_id} failed: {message}", session_id = redact_session_id(&session_id));
        }
        self.acp_step(Event::SteerSettled(SteerSettled {
            session_id,
            steer_id,
            outcome,
        }));
    }
}

/// The reply as the model's outcome. `unsupported` means the agent does not
/// steer after all (a restarted agent): stop the turn and send instead.
pub(crate) fn steer_outcome(result: Result<Option<Value>, WsError>) -> SteerOutcome {
    match result {
        Ok(reply) => match reply.as_ref().and_then(|r| r.get("outcome")).and_then(Value::as_str) {
            Some("injected") => SteerOutcome::Injected,
            _ => SteerOutcome::PromptRequired,
        },
        Err(e) if e.code == WsErrorCode::Unsupported.as_str() => SteerOutcome::Unavailable,
        // A lost reply or `outcome_unknown`: the steer may have landed.
        Err(e) if crate::chat::is_outcome_uncertain(&e) => SteerOutcome::Uncertain,
        Err(e) => SteerOutcome::Failed { message: e.message },
    }
}
