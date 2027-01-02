//! Helpers for `close_session`: a close during a running turn cancels the
//! turn, waits for its terminator, and only then closes the session, so a
//! closing session ends with exactly one `prompt_complete` followed by
//! `session_closed`.

use super::launch::LeftCopy;
use super::*;
use crate::acp::session::{cancel_permissions, BackgroundCommandList, ClosingReservation};

/// How long a close waits for the cancelled turn to reach its terminator.
const TURN_TERMINATOR_WAIT: Duration = Duration::from_millis(5_250);
/// How long the agent has to answer a close or a delete. The session starts no
/// turn meanwhile.
const ANSWER_LIMIT: Duration = Duration::from_secs(30);

/// A session that is being closed or deleted, with what the cleanup needs.
pub(super) struct EndingSession {
    pub(super) state: Arc<Mutex<DriverState>>,
    pub(super) persistence: Option<Arc<SessionPersistence>>,
    pub(super) plan_server: Arc<crate::acp::host_mcp::parent::HostPlanServer>,
    pub(super) sinks: Vec<Arc<dyn EventSink>>,
    pub(super) agent_id: AgentId,
    pub(super) session_id: SessionId,
    /// Set when the host closes a copy of a chat that another agent took over.
    pub(super) left_copy: Option<LeftCopy>,
    /// Released when [`Self::close`] or [`Self::delete`] returns, so before
    /// the caller hears the answer.
    pub(super) _reserved: ClosingReservation,
}

impl EndingSession {
    /// Close the session: wait for the turn the close cancelled (`waiter`),
    /// then send `request`. When the turn does not end or the agent does not
    /// answer, the session is dropped locally all the same and the caller
    /// learns that the close was not clean. A session the agent refuses to
    /// close stays as it is.
    pub(super) async fn close<T>(
        self,
        waiter: Option<oneshot::Receiver<()>>,
        request: impl Future<Output = Result<T, agent_client_protocol::Error>>,
    ) -> Result<(), String> {
        let answer = match await_turn_terminator(waiter).await {
            Ok(()) => answer_in_time("session/close", request).await,
            Err(error) => Err(error),
        };
        let confirmed = match answer {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(refused)) => return Err(refused.to_string()),
            Err(error) => {
                log::warn!(
                    "[acp] session {} close: {error}; forcing local cleanup",
                    crate::logging::redact_session_id(&self.session_id.0)
                );
                Err(error)
            }
        };
        // While the session is still reserved, so a reopen on this agent cannot
        // record a new recipe or start a subagent first.
        if let Some(copy) = &self.left_copy {
            copy.closed(&self.session_id, &self.agent_id);
        }
        // The ephemeral mark is captured BEFORE the cleanup clears it:
        // backend-ephemeral sessions have no durable record to finalize.
        let (was_ephemeral, cleared_commands) = close_session_locally(
            &self.state,
            &self.plan_server,
            &self.agent_id,
            &self.session_id.0,
        )
        .await;
        let finalized = finalize_closed_session_if_durable(
            self.persistence.as_ref(),
            &self.agent_id,
            &self.session_id.0,
            was_ephemeral,
        )
        .await;
        announce_session_closed(
            &self.sinks,
            &self.agent_id,
            &self.session_id,
            cleared_commands,
        );
        if let (Err(_), Err(finalize_error)) = (&confirmed, &finalized) {
            log::warn!(
                "[acp] session {} history finalization after forced close failed: {finalize_error}",
                crate::logging::redact_session_id(&self.session_id.0)
            );
        }
        if self.left_copy.is_some() {
            // The copy is gone whatever the answer or its history says: the
            // agent that took the chat over may have ended that already.
            if let Err(error) = finalized {
                log::debug!("[acp] {error}");
            }
            return Ok(());
        }
        confirmed.and(finalized)
    }

    /// Delete the session with `request`. Without the agent's word it is not
    /// known to be gone, so then the session stays as it is.
    pub(super) async fn delete<T>(
        self,
        request: impl Future<Output = Result<T, agent_client_protocol::Error>>,
    ) -> Result<(), String> {
        answer_in_time("session/delete", request)
            .await?
            .map_err(|error| error.to_string())?;
        cancel_permissions(&self.state, &self.session_id.0).await;
        let (closing, stopped_working) = {
            let mut state = self.state.lock();
            // No `session_closed` follows a delete, so clients hear the end
            // of the agent's own work here.
            let stopped_working = state.unprompted().end(&self.session_id.0);
            (
                state.begin_close_session(&self.session_id.0),
                stopped_working,
            )
        };
        if stopped_working {
            self.plan_server
                .end_unprompted_work(&self.agent_id.0, &self.session_id.0);
            events::emit_agent_working(&self.sinks, &self.agent_id, &self.session_id.0, false);
        }
        if let Some(cleared) = closing.cleared_commands {
            events::emit_background_commands(
                &self.sinks,
                &self.agent_id,
                &self.session_id.0,
                cleared,
            );
        }
        closing.pending.cancel_now();
        end_questions(&self.state, &self.session_id.0);
        self.plan_server
            .unregister_session(&self.agent_id.0, &self.session_id.0);
        Ok(())
    }
}

/// Send `request`, another close, when the agent took `reopen` although the
/// session was closed meanwhile. The clients heard of the first close, so
/// nothing else follows.
pub(super) async fn close_overtaken_reopen<T>(
    reopen: &ReopenReservation,
    session_id: &SessionId,
    request: impl Future<Output = Result<T, agent_client_protocol::Error>>,
) {
    let Some(_reserved) = reopen.close_again() else {
        return;
    };
    let chat = crate::logging::redact_session_id(&session_id.0);
    match answer_in_time("session/close", request).await {
        Ok(Ok(_)) => log::info!("[acp] closed session {chat} again after a late reopen"),
        // It closed the session already.
        Ok(Err(error)) => log::debug!("[acp] session {chat} is not closed again: {error}"),
        Err(error) => log::warn!("[acp] session {chat} may stay on its agent: {error}"),
    }
}

/// The answer to `request`, or an error when it did not come within
/// [`ANSWER_LIMIT`]. The connection drops an answer that comes later.
pub(super) async fn answer_in_time<T>(
    method: &str,
    request: impl Future<Output = T>,
) -> Result<T, String> {
    tokio::time::timeout(ANSWER_LIMIT, request)
        .await
        .map_err(|_| format!("the agent did not answer {method} within {ANSWER_LIMIT:?}"))
}

/// Await the turn terminator registered through `DriverState::wait_turn_idle`
/// (`None` means the session had no running turn). Errors on timeout or when
/// the waiter is dropped; the caller then forces local cleanup.
pub(super) async fn await_turn_terminator(
    waiter: Option<oneshot::Receiver<()>>,
) -> Result<(), String> {
    let Some(waiter) = waiter else {
        return Ok(());
    };
    match tokio::time::timeout(TURN_TERMINATOR_WAIT, waiter).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) => Err("turn idle waiter was dropped".to_string()),
        Err(_) => Err(format!(
            "session close timed out waiting for the cancelled turn after {TURN_TERMINATOR_WAIT:?}"
        )),
    }
}

/// Forget a closing session locally: drop its workspace root and marks, finish
/// any turn bookkeeping, resolve its pending permissions, questions and
/// elicitations as cancelled, and evict its host-plan registration. Returns
/// whether the session was ephemeral (captured before the marks clear) and
/// its emptied command list for [`announce_session_closed`].
pub(super) async fn close_session_locally(
    state: &Mutex<DriverState>,
    plan_server: &crate::acp::host_mcp::parent::HostPlanServer,
    agent_id: &AgentId,
    session_id: &str,
) -> (bool, Option<BackgroundCommandList>) {
    cancel_permissions(state, session_id).await;
    let closing = state.lock().begin_close_session(session_id);
    closing.pending.cancel_now();
    end_questions(state, session_id);
    plan_server.unregister_session(&agent_id.0, session_id);
    (closing.was_ephemeral, closing.cleared_commands)
}

/// Answer the open questions and elicitations of `session_id` as cancelled.
fn end_questions(state: &Mutex<DriverState>, session_id: &str) {
    let questions = state.lock().finish_turn_questions(session_id);
    for question in questions {
        let _ = question.responder.respond(serde_json::json!({
            "questionId": question.question_id,
            "cancelled": true,
        }));
    }
    let elicitations = state.lock().finish_turn_elicitations(session_id);
    for elicitation in elicitations {
        cancel_elicitation(elicitation);
    }
    crate::acp::session::child_requests::flush_child_requests(state);
}

/// Tell every sink the session was closed on request, after clearing the
/// commands it listed.
pub(super) fn announce_session_closed(
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session_id: &SessionId,
    cleared_commands: Option<BackgroundCommandList>,
) {
    if let Some(cleared) = cleared_commands {
        events::emit_background_commands(sinks, agent_id, &session_id.0, cleared);
    }
    let event = SessionClosedEvent {
        agent_id: agent_id.clone(),
        session_id: session_id.clone(),
        reason: AgentExitReason::Closed,
    };
    events::fan_out(
        sinks,
        Some(session_id.0.as_str()),
        events::EVENT_SESSION_CLOSED,
        &event,
    );
}

#[cfg(test)]
#[path = "close_tests.rs"]
mod tests;
