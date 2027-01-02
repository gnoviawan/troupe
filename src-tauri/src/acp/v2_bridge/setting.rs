//! "ACP v2 (preview)", a switch the user sets for one agent.

use crate::acp::config::AgentConfig;

/// The app setting that lists the config ids of the agents it is on for.
const SETTING: &str = "acpV2Agents";
/// An env entry that switches v2 on in tests.
pub(crate) const TEST_SWITCH: &str = "TROUPE_TEST_ACP_V2";

/// Whether to offer v2 to `config`. Read when the agent starts.
pub(crate) fn is_on(config: &AgentConfig) -> bool {
    // Tests have no app settings.
    if cfg!(test) && config.env.contains_key(TEST_SWITCH) {
        return is_on_in(&serde_json::json!([config.config_id]), config);
    }
    crate::acp::app_setting::read(SETTING).is_some_and(|agents| is_on_in(&agents, config))
}

/// An agent whose adapter (`acp::vendor`) needs the v1 wire stays on v1.
fn is_on_in(agents: &serde_json::Value, config: &AgentConfig) -> bool {
    let id = config.config_id.as_deref();
    id.is_some_and(|id| lists(agents, id))
        && crate::acp::vendor::Vendor::of(config).is_none_or(|vendor| vendor.takes_v2())
}

fn lists(agents: &serde_json::Value, id: &str) -> bool {
    agents
        .as_array()
        .is_some_and(|agents| agents.iter().any(|agent| agent == id))
}

#[cfg(test)]
#[path = "setting_tests.rs"]
mod tests;
