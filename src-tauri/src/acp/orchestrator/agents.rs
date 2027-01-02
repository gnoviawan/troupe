//! The engine's view of the launchable agents and the profiles that start
//! them: the listing, start-time resolution, and the move of switches an
//! older host saved under bare ids.

use super::aliases;
use crate::acp::agent_aliases::canonical_agent_id;
use crate::acp::config::AgentConfig;
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::profiles::{
    Launchable, LaunchableAgent, ResolvedProfile, SubagentProfile,
};
use crate::acp::orchestrator::run::{AgentListing, StartError};

/// The config id prefix the renderer saves a catalog agent under: the
/// installed agent `x` is the registry's `acp-registry:x`.
pub(super) const REGISTRY_PREFIX: &str = "acp-registry:";

impl OrchestratorEngine {
    /// Switches were once saved under an installed agent's bare id, which
    /// the move to profiles kept as a default profile whose id and agent are
    /// that bare id: any such id without the config-id prefix that the
    /// registry lacks, since registry keys are never removed. An agent the
    /// registry lacked had only that row, so its profile moves to the config
    /// id. An agent the registry knew also had its own row, which the bare
    /// switch never applied to, so that profile is dropped. The move applies
    /// in memory even when it cannot be saved, and a later registry record
    /// or install cannot lift a block. An unreadable registry cannot tell
    /// the two apart, so the move waits, and the bare switch keeps applying
    /// through [`Launchable`]'s fallback.
    pub(super) fn migrate_bare_switches(&self) {
        if !self.registry.loaded() {
            log::warn!("[orchestrator] known agents unreadable; bare sub-agent switches kept");
            return;
        }
        let moved = self.settings.apply_and_save(|settings| {
            let (bare, kept): (Vec<SubagentProfile>, Vec<SubagentProfile>) =
                std::mem::take(&mut settings.profiles)
                    .into_iter()
                    .partition(|profile| {
                        profile.id == profile.agent_id
                            && !profile.id.starts_with(REGISTRY_PREFIX)
                            && !self.registry.contains(&profile.id)
                    });
            settings.profiles = kept;
            for profile in bare {
                let key = format!("{REGISTRY_PREFIX}{}", profile.id);
                let taken = settings
                    .profiles
                    .iter()
                    .any(|other| other.id.eq_ignore_ascii_case(&key));
                if !taken && !self.registry.contains(&key) {
                    settings.profiles.push(SubagentProfile {
                        id: key.clone(),
                        agent_id: key,
                        ..profile
                    });
                }
            }
        });
        if let Err(error) = moved {
            log::warn!("[orchestrator] could not save the moved sub-agent switches: {error}");
        }
    }

    /// The launchable agents: the known-agents registry merged with the
    /// installed overlay, one entry per config id. Command, args and env
    /// never leave the host.
    pub(crate) fn launchable(&self) -> Launchable {
        self.registry.reload();
        let stored = super::stored_agents::read(self.store.as_deref());
        let mut agents: Vec<LaunchableAgent> = self
            .registry
            .list()
            .into_iter()
            .map(|known| LaunchableAgent {
                key: known.agent_id,
                name: known.name,
            })
            .collect();
        if let Some(configs) = &stored {
            agents = configs
                .iter()
                .filter_map(|config| {
                    Some(LaunchableAgent {
                        key: config.config_id.clone()?,
                        name: config.name.clone(),
                    })
                })
                .collect();
        }
        aliases::merge(&mut agents);
        if let Some(installed) = &self.installed {
            for agent in installed.installed_agents() {
                let key = aliases::install_key(&agent.agent_id);
                if aliases::listed(&agents, &key).is_none() {
                    agents.push(LaunchableAgent {
                        key,
                        name: canonical_agent_id(&agent.agent_id).to_string(),
                    });
                }
            }
        }
        agents.sort_by(|a, b| a.key.cmp(&b.key));
        Launchable {
            agents,
            // Saved composer keys are authoritative; bare migration fallback is legacy only.
            bare_fallback: stored.is_none() && !self.registry.loaded(),
        }
    }

    /// Every profile, stored and implicit, with its agent's name.
    pub fn profiles(&self) -> Vec<ResolvedProfile> {
        self.launchable().resolve(&self.settings.get())
    }

    /// One entry per startable profile, stored then implicit: the profile
    /// id, its agent's name and key, and the profile's switch, default model
    /// and description.
    pub fn list_agents(&self) -> Vec<AgentListing> {
        self.profiles()
            .into_iter()
            .filter_map(|resolved| {
                let profile = resolved.profile;
                Some(AgentListing {
                    name: resolved.agent_name?,
                    agent_id: profile.id,
                    agent: profile.agent_id,
                    allowed: profile.enabled,
                    default_model: profile.model,
                    description: profile.description,
                })
            })
            .collect()
    }

    /// The listing key `agent` names: a bare catalog id the registry does
    /// not know is the installed agent's `acp-registry:` config id.
    pub(crate) fn canonical_agent(&self, agent: &str) -> String {
        self.registry.reload();
        let installed = self.installed.as_ref().is_some_and(|installed| {
            installed.installed_agents().iter().any(|known| {
                known.agent_id == agent
                    || canonical_agent_id(&known.agent_id) == canonical_agent_id(agent)
            })
        });
        if installed
            && !self
                .launchable()
                .agents
                .iter()
                .any(|known| known.key == agent)
        {
            let key = aliases::install_key(agent);
            self.listed_key(key)
        } else {
            self.listed_key(agent.to_string())
        }
    }

    /// The key `key`'s agent is listed under, when that agent has aliases.
    fn listed_key(&self, key: String) -> String {
        if !aliases::has_aliases(&key) {
            return key;
        }
        let launchable = self.launchable();
        aliases::listed(&launchable.agents, &key).map_or(key, |known| known.key.clone())
    }

    /// The launch config of `agent` for a chat started outside a parent
    /// chat and outside every project (Crew), or `None` when no launchable
    /// agent has that key.
    pub(crate) fn launch_config(&self, agent: &str) -> Option<AgentConfig> {
        self.resolve_agent_in(agent, None).ok()
    }

    /// [`Self::launch_config`] for a chat in `project_id` (Troupe MCP).
    pub(crate) fn launch_config_in(&self, agent: &str, project_id: &str) -> Option<AgentConfig> {
        self.resolve_agent_in(agent, Some(project_id)).ok()
    }

    #[cfg(test)]
    pub(super) fn resolve_agent(&self, agent: &str) -> Result<AgentConfig, StartError> {
        self.resolve_agent_in(agent, None)
    }

    /// Resolve the launch config of `agent` in `project_id`: the
    /// known-agents registry first, then the installed-agents overlay.
    pub(super) fn resolve_agent_in(
        &self,
        agent: &str,
        project_id: Option<&str>,
    ) -> Result<AgentConfig, StartError> {
        // The spawn path records launch configs into the automation
        // service's registry; read the file it writes, not a startup copy.
        self.registry.reload();
        let launchable = self.launchable();
        if aliases::has_aliases(agent) {
            return aliases::listed(&launchable.agents, agent)
                .and_then(|known| self.resolve_aliased(&known.key, project_id))
                .ok_or_else(|| StartError::UnknownAgent {
                    agent: agent.to_string(),
                    allowed: Vec::new(),
                });
        }
        if !launchable.agents.iter().any(|known| known.key == agent) {
            return Err(StartError::UnknownAgent {
                agent: agent.to_string(),
                allowed: Vec::new(),
            });
        }
        let stored = super::stored_agents::read(self.store.as_deref())
            .unwrap_or_default()
            .into_iter()
            .find(|config| config.config_id.as_deref() == Some(agent));
        let own = stored.as_ref().map(|config| &config.env);
        if let Some(config) = self.registry.resolve_in(agent, project_id, own) {
            return Ok(config);
        }
        if let Some(config) = stored {
            return Ok(self.registry.with_project_env(config, project_id));
        }
        if let Some(installed) = &self.installed {
            let registry_id = agent.strip_prefix(REGISTRY_PREFIX).unwrap_or(agent);
            if let Some(config) = installed
                .installed_agents()
                .into_iter()
                .find(|known| known.agent_id == registry_id)
                .map(|known| AgentConfig {
                    config_id: Some(format!("{REGISTRY_PREFIX}{}", known.agent_id)),
                    name: known.agent_id,
                    command: known.command,
                    args: known.args,
                    env: std::collections::HashMap::new(),
                    allow_terminal: false,
                })
            {
                return Ok(self.registry.with_project_env(config, project_id));
            }
        }
        Err(StartError::UnknownAgent {
            agent: agent.to_string(),
            allowed: Vec::new(),
        })
    }
}
