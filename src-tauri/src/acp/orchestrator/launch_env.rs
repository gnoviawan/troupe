//! The launch config of a run: the caller's own when the run uses the
//! caller's agent, else the one known for the project of the root chat.

use crate::acp::config::{AgentConfig, AgentId};
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::run::{CallerRef, StartError};
use crate::automation::agents::agent_key;

/// The shared agent configs, whose env is each agent's own.
pub(crate) fn stored_agent_configs() -> Option<Vec<AgentConfig>> {
    let engine = super::installed()?;
    super::stored_agents::read(engine.store.as_deref())
}

impl OrchestratorEngine {
    pub(super) fn resolve_for_caller(
        &self,
        agent: &str,
        caller: &CallerRef,
        root: &str,
    ) -> Result<AgentConfig, StartError> {
        self.resolve_under(agent, Some(caller), &caller.agent, root)
    }

    /// `agent` stays subject to the gates of [`Self::resolve_agent_in`].
    pub(super) fn resolve_under(
        &self,
        agent: &str,
        caller: Option<&CallerRef>,
        root_agent: &AgentId,
        root: &str,
    ) -> Result<AgentConfig, StartError> {
        let nested = caller.and_then(|caller| {
            let ledger = self.ledger.lock();
            let run = ledger.run_with_session(caller)?;
            Some((
                run.parent_agent.clone(),
                run.execution_policy.as_ref().map(|(c, _, _)| c.clone()),
            ))
        });
        let root_agent = nested.as_ref().map_or(root_agent, |(parent, _)| parent);
        let launch = self.manager.agent_launch(root_agent);
        let launched_in = launch
            .as_ref()
            .and_then(|launch| launch.project_id.clone())
            .filter(|project| !project.is_empty());
        let project = self.project_id(root).or_else(|| launched_in.clone());
        let resolved = self.resolve_agent_in(agent, project.as_deref())?;
        let same = |config: &AgentConfig| crate::acp::agent_aliases::same_config(&agent_key(config), agent);
        let inherited = match nested {
            Some((_, config)) => config.filter(same),
            None => None,
        }
        .or_else(|| {
            // A launch made for another project keeps that project's env.
            let elsewhere = launched_in.is_some() && launched_in != project;
            launch
                .filter(|launch| !elsewhere && same(&launch.config))
                .map(|launch| launch.config)
        });
        match inherited {
            Some(config) => {
                log::info!(
                    "[orchestrator] a run on its caller's agent takes the caller's launch config"
                );
                Ok(config)
            }
            None => Ok(resolved),
        }
    }
}

#[cfg(test)]
#[path = "launch_env_tests.rs"]
mod tests;
