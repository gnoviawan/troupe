//! A queued prompt steered into the running turn: the `steer_prompt` command
//! an [`model::acp::Effect::SteerPrompt`] asks for, and its reply back to the
//! model (`acpSteerPrompt` + the outcome handling in `prompt-steer.ts`). And its opposite, Stop.

use client::link::Status;
use model::acp::Event;
use model::acp::steer::{SteerOutcome, SteerSettled};
use model::log_ids::{redact_in, redact_session_id};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsErrorCode, WsRequestType};

use crate::State;
use crate::sync::Pending;

const STOP_FAILED: &str = "Could not stop the turn";

impl State {
    /// `cancel_prompt`. One that names its turn can go out again whenever the link is back: the
    /// host leaves every other turn alone. One that doesn't would end whatever runs by then, so
    /// it goes out now or not at all.
    pub(crate) fn stop_turn(&mut self, agent_id: &str, session_id: &str, turn_id: Option<String>) {
        let failed = Pending::Host(STOP_FAILED);
        let mut payload = json!({ "agentId": agent_id, "sessionId": session_id });
        if let Some(turn_id) = turn_id {
            payload["turnId"] = json!(turn_id);
            return self.command(WsRequestType::CancelPrompt, payload, Pending::Stop(session_id.to_owned(), turn_id));
        }
        if self.session.chat.acp.is_oneshot_session(session_id) {
            // Nothing else ever runs in it.
            return self.command(WsRequestType::CancelPrompt, payload, failed);
        }
        if self.session.status != Status::Live {
            log::warn!("[chat] the link is down; a stop that names no turn was not sent");
            return self.toast_error(STOP_FAILED, "");
        }
        self.call(WsRequestType::CancelPrompt, payload, failed);
    }

    /// From now on, another Stop of the same turn means everything (`State::cancel_prompt`).
    pub(crate) fn stop_answered(&mut self, session_id: String, turn_id: String, result: Result<Option<Value>, WsError>) {
        if let Err(e) = result {
            log::warn!("[chat] a stop failed: {}: {}", e.code, redact_in(&e.message, &session_id));
            self.toast_error(STOP_FAILED, &e.message);
        }
        self.acp_step(Event::StopAnswered(session_id, turn_id));
    }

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
            log::warn!("[chat] the steer into {session_id} failed: {}", redact_in(message, &session_id), session_id = redact_session_id(&session_id));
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
        Err(e) if e.code == WsErrorCode::OutcomeUnknown.as_str() && e.message == model::acp::steer_late::UNANSWERED => {
            SteerOutcome::Unanswered
        }
        // A lost reply or `outcome_unknown`: the steer may have landed.
        Err(e) if crate::chat::is_outcome_uncertain(&e) => SteerOutcome::Uncertain,
        Err(e) => SteerOutcome::Failed { message: e.message },
    }
}
