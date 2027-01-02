//! Known agents whose registry id has a legacy alias (`opencode-v2`).
//! Records keep the id they were saved under; lookups accept either.

use super::{scoped_env, sorted, Known};
use crate::acp::agent_aliases::config_ids;
use crate::acp::config::AgentConfig;
use crate::acp::opencode_launch::{follow_saved, is_opencode_config, saved_config};

/// The saved config of `agent`'s family, when `agent` is OpenCode.
pub(super) fn saved_for(agent: &str) -> Option<AgentConfig> {
    if !is_opencode_config(agent) {
        return None;
    }
    let configs = crate::acp::orchestrator::stored_agent_configs()?;
    saved_config(&configs, agent).cloned()
}

pub(super) fn saved_env(saved: Option<&AgentConfig>) -> Option<scoped_env::Env> {
    saved.map(|config| sorted(&config.env))
}

/// The key of the record that serves `agent`: the saved config's, else the
/// canonical one, else a legacy one.
pub(super) fn record_key(known: &Known, agent: &str, saved: Option<&AgentConfig>) -> String {
    let ids = config_ids(agent);
    if ids.is_empty() {
        return agent.to_string();
    }
    let preferred = saved.and_then(|config| config.config_id.as_ref());
    preferred
        .into_iter()
        .chain(&ids)
        .find(|id| known.agents.contains_key(*id))
        .cloned()
        .unwrap_or_else(|| agent.to_string())
}

/// `config`, read from the record `key`, as the launch of `agent`. It keeps
/// the id asked for, so a reopened chat keeps its identity.
pub(super) fn served(
    mut config: AgentConfig,
    key: &str,
    agent: &str,
    saved: Option<&AgentConfig>,
) -> AgentConfig {
    if key != agent {
        log::info!("[acp-opencode] {agent} starts from the launch recorded as {key}");
        config.config_id = Some(agent.to_string());
    }
    if let Some(saved) = saved {
        follow_saved(&mut config, saved);
    }
    config
}

#[cfg(test)]
#[path = "aliases_tests.rs"]
mod tests;
