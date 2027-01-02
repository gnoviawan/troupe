//! Agents with a legacy alias (`opencode-v2`) in the listing and resolution.
//! One entry stands for the agent, under the id its saved config has, so a
//! client finds that config by the exact id.

use std::collections::HashMap;

use crate::acp::agent_aliases::{canonical_agent_id, config_ids, is_legacy_config, same_config};
use crate::acp::config::AgentConfig;
use crate::acp::opencode_launch::{preferred_install, refresh_now, saved_config};
use crate::acp::orchestrator::agents::REGISTRY_PREFIX;
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::profiles::LaunchableAgent;

/// Whether `key` is the config id of an agent with aliases.
pub(super) fn has_aliases(key: &str) -> bool {
    !config_ids(key).is_empty()
}

/// The config id an install of `registry_id` is listed under.
pub(super) fn install_key(registry_id: &str) -> String {
    format!("{REGISTRY_PREFIX}{}", canonical_agent_id(registry_id))
}

/// Keep one entry per agent: the canonical id when it is listed.
pub(super) fn merge(agents: &mut Vec<LaunchableAgent>) {
    let shadowed: Vec<String> = agents
        .iter()
        .filter(|agent| is_legacy_config(&agent.key))
        .filter(|agent| {
            agents
                .iter()
                .any(|other| !is_legacy_config(&other.key) && same_config(&other.key, &agent.key))
        })
        .map(|agent| agent.key.clone())
        .collect();
    agents.retain(|agent| !shadowed.contains(&agent.key));
}

/// The listed entry of `key`'s agent.
pub(super) fn listed<'a>(agents: &'a [LaunchableAgent], key: &str) -> Option<&'a LaunchableAgent> {
    agents
        .iter()
        .find(|agent| agent.key == key)
        .or_else(|| agents.iter().find(|agent| same_config(&agent.key, key)))
}

impl OrchestratorEngine {
    /// The launch config of the agent listed as `key`, from its records,
    /// saved config and installs under any of its ids.
    pub(super) fn resolve_aliased(
        &self,
        key: &str,
        project_id: Option<&str>,
    ) -> Option<AgentConfig> {
        let stored = super::stored_agents::read(self.store.as_deref()).unwrap_or_default();
        let saved = saved_config(&stored, key);
        let mut config = self
            .registry
            .resolve_saved(key, project_id, saved)
            .or_else(|| {
                saved.map(|config| self.registry.with_project_env(config.clone(), project_id))
            })
            .or_else(|| {
                let installs = self.installed.as_ref()?.installed_agents();
                let id = key.strip_prefix(REGISTRY_PREFIX)?;
                let record = preferred_install(&installs, id)?;
                let config = AgentConfig {
                    config_id: Some(key.to_string()),
                    name: canonical_agent_id(&record.agent_id).to_string(),
                    command: record.command.clone(),
                    args: record.args.clone(),
                    env: HashMap::new(),
                    allow_terminal: false,
                };
                Some(self.registry.with_project_env(config, project_id))
            })?;
        if let Some(installs) = &self.installed {
            refresh_now(&mut config, installs);
        }
        Some(config)
    }
}

#[cfg(test)]
#[path = "aliases_tests.rs"]
mod tests;
