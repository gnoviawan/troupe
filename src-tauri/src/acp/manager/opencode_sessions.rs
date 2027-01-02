//! OpenCode sessions in the driver.

use super::*;

/// Take a signal of this area.
pub(super) async fn deliver(
    _state: &Mutex<DriverState>,
    _persistence: Option<&Arc<SessionPersistence>>,
    _sinks: &[Arc<dyn EventSink>],
    _agent_id: &AgentId,
    _session: &str,
    _body: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    Ok(true)
}
