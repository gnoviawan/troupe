//! "ACP v2 (preview)", a switch the user sets for one agent.

use crate::acp::config::AgentConfig;

/// The app setting that lists the config ids of the agents it is on for.
const SETTING: &str = "acpV2Agents";

/// Whether to offer v2 to `config`. Read when the agent starts.
pub(crate) fn is_on(config: &AgentConfig) -> bool {
    crate::acp::app_setting::read(SETTING).is_some_and(|agents| is_on_in(&agents, config))
}

/// An agent with an adapter of its own (`acp::vendor`) stays on v1, which is
/// what that adapter reads and writes.
fn is_on_in(agents: &serde_json::Value, config: &AgentConfig) -> bool {
    let id = config.config_id.as_deref();
    id.is_some_and(|id| lists(agents, id)) && crate::acp::vendor::Vendor::of(config).is_none()
}

fn lists(agents: &serde_json::Value, id: &str) -> bool {
    agents
        .as_array()
        .is_some_and(|agents| agents.iter().any(|agent| agent == id))
}

#[cfg(test)]
#[path = "setting_tests.rs"]
mod tests;
