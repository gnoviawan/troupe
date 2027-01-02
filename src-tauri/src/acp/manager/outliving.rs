//! The driver's side of the async questions that outlive their turn
//! (`session::outliving`).

use agent_client_protocol::v1::schema::{CreateElicitationRequest, ElicitationMode, Meta};
use serde_json::{Map, Value};

use super::*;
use crate::acp::session::PendingElicitation;

/// Whether an elicitation is a question the agent does not wait for.
pub(super) fn is_async(meta: Option<&Meta>) -> bool {
    meta.and_then(|meta| meta.get("codex"))
        .and_then(|codex| codex.get("delivery"))
        .and_then(Value::as_str)
        == Some("async")
}

/// Keep the elicitation just parked as `request_id` open across turns when
/// it is an async question. Returns whether it stays.
pub(super) fn keep_open(
    state: &mut DriverState,
    request_id: &str,
    request: &CreateElicitationRequest,
) -> bool {
    let asked_async =
        matches!(request.mode, ElicitationMode::Form(_)) && is_async(request.meta.as_ref());
    let open = asked_async && state.keep_question_open(request_id);
    if open {
        log::info!(
            "[acp] elicitation {request_id} is an async question; it stays open across turns"
        );
    }
    open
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
