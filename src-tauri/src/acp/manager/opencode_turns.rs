//! OpenCode turns in the driver.

use super::*;

/// Take a signal of this area.
pub(super) async fn deliver(
    state: &Mutex<DriverState>,
    _persistence: Option<&Arc<SessionPersistence>>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session: &str,
    body: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or_default();
    match kind {
        // OpenCode works outside a prompt, also while it sends nothing.
        "turns.working" | "turns.handover" => {
            let began = state
                .lock()
                .opencode_works(session, kind == "turns.handover");
            if began {
                report(sinks, agent_id, session);
            }
        }
        "turns.rests" => state.lock().opencode_rests(session),
        kind => log::warn!("[acp-opencode] unknown turns signal {kind:?}"),
    }
    Ok(true)
}

/// A turn of `session` ended. Work the adapter handed over goes on.
pub(super) fn handed_over(
    state: &Mutex<DriverState>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session: &str,
) {
    let began = state.lock().opencode_handed_over(session);
    if began {
        report(sinks, agent_id, session);
    }
}

fn report(sinks: &[Arc<dyn EventSink>], agent_id: &AgentId, session: &str) {
    log::info!(
        "[acp-opencode] session {} works outside a turn",
        crate::logging::redact_session_id(session)
    );
    crate::acp::events::emit_agent_working(sinks, agent_id, session, true);
}

#[cfg(test)]
#[path = "opencode_turns_loop_tests.rs"]
mod loop_tests;
