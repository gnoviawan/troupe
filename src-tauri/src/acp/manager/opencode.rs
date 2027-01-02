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
    _state: &Mutex<DriverState>,
    _persistence: Option<&Arc<SessionPersistence>>,
    _sinks: &[Arc<dyn EventSink>],
    _agent_id: &AgentId,
    _session: &str,
    body: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or_default();
    match kind.split('.').next().unwrap_or_default() {
        "safety" => super::opencode_safety::deliver(_state, _persistence, _sinks, _agent_id, _session, body).await,
        "sessions" => super::opencode_sessions::deliver(_state, _persistence, _sinks, _agent_id, _session, body).await,
        "prompt" => super::opencode_prompt::deliver(_state, _persistence, _sinks, _agent_id, _session, body).await,
        "turns" => super::opencode_turns::deliver(_state, _persistence, _sinks, _agent_id, _session, body).await,
        "status" => super::opencode_status::deliver(_state, _persistence, _sinks, _agent_id, _session, body).await,
        "errors" => super::opencode_errors::deliver(_state, _persistence, _sinks, _agent_id, _session, body).await,
        _ => {
            log::warn!("[acp-opencode] unknown signal {kind:?}");
            Ok(true)
        }
    }
}
