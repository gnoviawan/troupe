//! #2205: no subagent row or tool call stays running after its owner is
//! gone. A subagent that settles closes the tool calls it left open, and a
//! dead agent's teardown ends the subagent work it still showed active.

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::native_subagents::{card_status, deliver_routed, record_update};
use crate::acp::config::AgentId;
use crate::acp::session::{ChildRoute, DriverState};
use crate::acp::session_persistence::SessionPersistence;
use crate::acp::subagents::{SubagentEndReason, SubagentSource, SubagentState, AGENT_EXITED_ERROR};
use crate::web::EventSink;

/// The status that closes a settled child's still-open tool calls: a child
/// that completed finished its calls; any other end cut them off.
pub(super) fn settled_call_status(state: &SubagentState) -> &'static str {
    match state {
        SubagentState::Idle { end } if end.reason == SubagentEndReason::Completed => "completed",
        _ => "failed",
    }
}

/// `tool_call_update`s that give each tool call `child` left open the
/// terminal `status`, on its chat under its dispatch.
pub(super) fn close_open_calls(
    state: &mut DriverState,
    child: &str,
    route: &ChildRoute,
    status: &str,
) -> Vec<Value> {
    let calls = state.take_subagent_open_calls(child);
    if !calls.is_empty() {
        log::info!(
            "[acp] subagent {} settled with {} open tool call(s); closed them as {status}",
            crate::logging::redact_session_id(child),
            calls.len()
        );
    }
    calls
        .into_iter()
        .map(|call| {
            json!({
                "sessionId": route.root_session_id,
                "update": {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": call,
                    "status": status,
                    "_meta": { "claudeCode": { "parentToolUseId": route.dispatch_id } },
                },
            })
        })
        .collect()
}

/// An orchestrated child's prompt turn is its run: when it ends, close the
/// tool calls the child left open. `completed` only for a turn the agent
/// ended normally. Empty for a chat session.
pub(super) fn settle_child_turn_calls(
    state: &mut DriverState,
    session_id: &str,
    outcome: &Result<
        agent_client_protocol::schema::v1::StopReason,
        crate::acp::events::AcpErrorDetail,
    >,
) -> Vec<Value> {
    use agent_client_protocol::schema::v1::StopReason;
    let Some(route) = state.subagent_route(session_id) else {
        return Vec::new();
    };
    let status = match outcome {
        Ok(StopReason::Cancelled) | Err(_) => "failed",
        Ok(_) => "completed",
    };
    close_open_calls(state, session_id, &route, status)
}

/// End the work this dying agent still shows active, from its own teardown
/// before the session writers close: its native and tool-mapped subagent
/// records end `failed` (the process that ran them exited), and every tool
/// call its subagent sessions left open is marked `failed`. Orchestrated
/// records are settled by `native_subagents::settle_orphaned_runs`. On
/// process shutdown this is left to the next host start's reconcile, which
/// ends them `unexplained`.
pub(super) fn settle_native_work(
    runtime: &tokio::runtime::Runtime,
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
) {
    if persistence.is_some_and(|persistence| persistence.is_process_shutdown()) {
        return;
    }
    let now = crate::acp::session_persistence::now_millis();
    let updates = native_work_ends(&mut state.lock(), now);
    if updates.is_empty() {
        return;
    }
    log::info!(
        "[acp] {agent_id}: agent gone; ending {} open subagent card(s) and tool call(s)",
        updates.len()
    );
    if let Err(error) =
        runtime.block_on(deliver_routed(state, persistence, sinks, agent_id, updates))
    {
        log::warn!("[acp] {agent_id}: a dead agent's subagent end failed: {error}");
    }
}

/// The card updates [`settle_native_work`] delivers.
pub(super) fn native_work_ends(state: &mut DriverState, now_ms: u64) -> Vec<Value> {
    let next = SubagentState::ended_with(SubagentEndReason::Failed, AGENT_EXITED_ERROR);
    let ended = state.subagent_records().end_unsettled(
        |record| record.source == SubagentSource::Orchestrated,
        &next,
        now_ms,
    );
    let mut updates = Vec::new();
    for record in ended {
        updates.push(record_update(&record, card_status(&record.state), None));
        if let Some(route) = state.subagent_route(&record.id) {
            state.end_subagent(&record.id);
            updates.extend(close_open_calls(state, &record.id, &route, "failed"));
        }
    }
    for (child, route) in state.subagent_routes_with_open_calls() {
        updates.extend(close_open_calls(state, &child, &route, "failed"));
    }
    updates
}
