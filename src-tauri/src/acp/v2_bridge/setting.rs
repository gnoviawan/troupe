//! "ACP v2 (preview)", a switch the user sets for one agent.

use crate::acp::config::AgentConfig;

/// The app setting that lists the config ids of the agents it is on for.
const SETTING: &str = "acpV2Agents";

/// Whether to offer v2 to `config`. Read when the agent starts.
pub(crate) fn is_on(config: &AgentConfig) -> bool {
    let Some(id) = config.config_id.as_deref() else {
        return false;
    };
    crate::acp::app_setting::read(SETTING).is_some_and(|agents| lists(&agents, id))
}

fn lists(agents: &serde_json::Value, id: &str) -> bool {
    agents
        .as_array()
        .is_some_and(|agents| agents.iter().any(|agent| agent == id))
}

#[cfg(test)]
#[path = "setting_tests.rs"]
mod tests;
