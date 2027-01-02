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
    match body.get("kind").and_then(Value::as_str).unwrap_or_default() {
        // OpenCode works outside a prompt, also while it sends nothing.
        "turns.working" => {
            let began = {
                let mut state = state.lock();
                state.session_root(session).is_some()
                    && !state.is_turn_active(session)
                    && !state.in_replay_window(session)
                    && state
                        .unprompted()
                        .hold(session, tokio::time::Instant::now())
            };
            if began {
                log::info!(
                    "[acp-opencode] session {} works outside a turn",
                    crate::logging::redact_session_id(session)
                );
                crate::acp::events::emit_agent_working(sinks, agent_id, session, true);
            }
        }
        kind => log::warn!("[acp-opencode] unknown turns signal {kind:?}"),
    }
    Ok(true)
}
