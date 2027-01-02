//! What the driver learns about Claude Agent ACP's session protocol from the
//! `initialize` answer.

use super::*;

/// The name the adapter gives itself.
const ADAPTER_NAME: &str = "@agentclientprotocol/claude-agent-acp";

/// Note on `state` whether the agent is Claude Agent ACP.
pub(super) fn note_agent(
    state: &Mutex<DriverState>,
    profile: &AgentRuntimeProfile,
    agent_name: Option<&str>,
) {
    let named = agent_name == Some(ADAPTER_NAME);
    let claude = profile.takes_ask_rules || named;
    state.lock().claude().set_agent(claude, named);
}
