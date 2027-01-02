//! The driver's side of the OpenCode adapter (`acp::vendor::opencode`).

use super::*;

/// Note on `state` whether the OpenCode adapter runs for `agent_id`.
pub(super) fn note_agent(state: &Mutex<DriverState>, agent_id: &AgentId) {
    let live = crate::acp::vendor::opencode::live(&agent_id.0);
    if live.is_some() {
        state.lock().opencode_mut().set(live);
    }
}

/// Take a signal only the OpenCode adapter sends.
pub(super) async fn deliver(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session: &str,
    body: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or_default();
    match kind.split('.').next().unwrap_or_default() {
        "turns" => super::opencode_turns::deliver(state, persistence, sinks, agent_id, session, body).await,
        "status" => super::opencode_status::deliver(state, persistence, sinks, agent_id, session, body).await,
        _ => {
            log::warn!("[acp-opencode] unknown signal {kind:?}");
            Ok(true)
        }
    }
}
