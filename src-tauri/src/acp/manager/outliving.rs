//! The driver's side of the requests that outlive their turn
//! (`session::outliving`): async questions and the approvals of native
//! subagents.

use agent_client_protocol::v1::schema::{CreateElicitationRequest, ElicitationMode, Meta};
use serde_json::{Map, Value};

use super::*;
use crate::acp::session::{DrainedPermissions, PendingElicitation, TurnEnd};

/// Whether an elicitation is a question the agent does not wait for.
pub(super) fn is_async(meta: Option<&Meta>) -> bool {
    meta.and_then(|meta| meta.get("codex"))
        .and_then(|codex| codex.get("delivery"))
        .and_then(Value::as_str)
        == Some("async")
}

/// Park an elicitation. Returns its id and whether it outlives the turn.
pub(super) fn park_elicitation(
    state: &Mutex<DriverState>,
    session_id: String,
    request: &CreateElicitationRequest,
    responder: agent_client_protocol::Responder<CreateElicitationResponse>,
) -> (String, bool) {
    let asked_async =
        matches!(request.mode, ElicitationMode::Form(_)) && is_async(request.meta.as_ref());
    let mut state = state.lock();
    let request_id = state.register_elicitation(session_id, responder);
    let open = asked_async && state.keep_question_open(&request_id);
    if open {
        log::info!(
            "[acp] elicitation {request_id} is an async question; it stays open across turns"
        );
    }
    (request_id, open)
}

fn has_answer(content: &Map<String, Value>) -> bool {
    content.values().any(|value| match value {
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Null => false,
        _ => true,
    })
}

/// Take the elicitation an answer is for. An accepted answer to an async
/// question that reaches the agent while no turn runs makes the agent start
/// a turn of its own, so the session counts as working from here on.
/// (`acp::async_answer` sends such an answer as a prompt instead; this covers
/// a turn that ended in between.)
pub(super) fn take_elicitation(
    state: &Mutex<DriverState>,
    sinks: &[Arc<dyn EventSink>],
    plan_server: &crate::acp::host_mcp::parent::HostPlanServer,
    agent_id: &AgentId,
    request_id: &str,
    action: &str,
    content: Option<&Map<String, Value>>,
) -> Option<PendingElicitation> {
    let (taken, working) = {
        let mut state = state.lock();
        let open = state.is_open_question(request_id);
        let taken = state.take_elicitation(request_id)?;
        let starts = open
            && action == "accept"
            && content.is_some_and(has_answer)
            && !state.is_turn_active(&taken.session_id)
            && state
                .unprompted()
                .expect(&taken.session_id, tokio::time::Instant::now());
        if open {
            log::info!("[acp] async question {request_id} answered: {action}");
        }
        (taken, starts)
    };
    if working {
        log::info!(
            "[acp] session {}: the answer to an async question starts work outside a turn",
            crate::logging::redact_session_id(&taken.session_id)
        );
        plan_server.begin_unprompted_work(&agent_id.0, &taken.session_id);
        events::emit_agent_working(sinks, agent_id, &taken.session_id, true);
    }
    Some(taken)
}

/// End the approvals a turn leaves behind. Returns whether those of working
/// native children stay.
pub(super) async fn end_turn_permissions(
    state: &Mutex<DriverState>,
    session_id: &str,
    number: u64,
    outcome: &Result<StopReason, events::AcpErrorDetail>,
) -> bool {
    let (keep, drained) = {
        let mut state = state.lock();
        let keep = state.turn_leaves_children(session_id, number, TurnEnd::of(outcome));
        (keep, state.drain_turn(session_id, keep))
    };
    drained.cancel().await;
    keep
}

/// [`DriverState::finish_own_turn`] after [`end_turn_permissions`], with the
/// ids of the approvals that stay open.
pub(super) fn finish_turn(
    state: &Mutex<DriverState>,
    session_id: &str,
    number: u64,
    keep: bool,
) -> Option<(DrainedPermissions, Vec<String>)> {
    let (drained, kept) = state.lock().end_own_turn(session_id, number, keep)?;
    if !kept.is_empty() {
        log::info!(
            "[acp] session {}: {} approval(s) of running subagents stay open after the turn",
            crate::logging::redact_session_id(session_id),
            kept.len()
        );
    }
    Some((drained, kept))
}

/// End the approvals of native children that stopped working, and tell the
/// relay and the clients.
pub(super) async fn end_child_permissions(
    state: &Mutex<DriverState>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
) {
    let ended = state.lock().drain_ended_children();
    let Some((ended, drained)) = ended else {
        return;
    };
    log::info!(
        "[acp] {agent_id}: {} approval(s) ended with their subagent's work",
        ended.len()
    );
    drained.cancel().await;
    for (request_id, session_id) in ended {
        let event = events::PermissionResolvedEvent {
            agent_id: agent_id.clone(),
            session_id: SessionId::new(session_id),
            request_id,
            answered_by: None,
            refused_tool: None,
        };
        events::fan_out(
            sinks,
            Some(event.session_id.0.as_str()),
            events::EVENT_PERMISSION_RESOLVED,
            &event,
        );
    }
}
