//! Activity probe: the host-side evidence the idle reaper reads for one agent.
//!
//! The evidence lives on the agent's driver thread (`DriverState` and the ACP
//! terminal registry), so it is read through an [`AcpCommand::ActivityProbe`]
//! answered there — never from connection, subscription or presence state.
//!
//! Orchestrated sub-agent runs are the exception (issue #2222): their child
//! sessions live on the children's own drivers, so the parent's driver never
//! sees them. The orchestrator engine reports them through a
//! [`ParentActivitySource`], merged into the probe here. So are the turns the
//! host still makes ready, which the driver has not seen
//! ([`crate::web::starting_turns`]).

use std::time::Instant;

use super::*;
use crate::acp::AgentActivity;

/// What the orchestrator knows about the runs one agent parents.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ParentActivity {
    /// Runs that have not settled, plus starts still in flight.
    pub busy_runs: usize,
    /// The last time one of those runs showed activity (a turn, a tool call,
    /// a message, a settle, a wake delivery).
    pub last_active_at: Option<Instant>,
}

/// The orchestrator's side of the reap decision for parent agents.
pub(crate) trait ParentActivitySource: Send + Sync {
    fn parent_activity(&self, agent_id: &AgentId) -> ParentActivity;
}

impl AcpManager {
    /// Install the source of orchestrated-run activity (the orchestrator
    /// engine). Replaces any earlier source.
    pub(crate) fn set_parent_activity_source(
        &self,
        source: std::sync::Weak<dyn ParentActivitySource>,
    ) {
        *self.parent_activity.lock() = Some(source);
    }

    /// Probe one agent's activity evidence. Errors when the agent is unknown or
    /// its driver is gone.
    pub async fn agent_activity(&self, agent_id: &AgentId) -> Result<AgentActivity, String> {
        let tx = self.command_tx(agent_id)?;
        // Read first: a turn is no longer starting once the driver has it.
        let starting = self.starting_turns.on(agent_id);
        let mut activity: AgentActivity =
            send_command(&tx, |reply| AcpCommand::ActivityProbe { reply }).await?;
        activity.active_turns = activity.active_turns.max(starting);
        let source = self
            .parent_activity
            .lock()
            .as_ref()
            .and_then(|s| s.upgrade());
        if let Some(source) = source {
            merge_parent_activity(&mut activity, source.parent_activity(agent_id));
        }
        Ok(activity)
    }

    /// Probe every live agent: `(agent id, activity)` with the `last_active_at`
    /// stamp. An agent whose driver vanished between listing and probing is
    /// skipped (it is already gone).
    pub async fn list_agent_activity(&self) -> Vec<(AgentId, AgentActivity)> {
        let mut out = Vec::new();
        for agent_id in self.list_agents() {
            match self.agent_activity(&agent_id).await {
                Ok(activity) => out.push((agent_id, activity)),
                Err(error) => {
                    log::debug!("[acp] activity probe skipped agent {agent_id}: {error}");
                }
            }
        }
        out
    }
}

/// Count the parent's unsettled runs as evidence and let a newer sub-agent
/// stamp refresh its `last_active_at`.
fn merge_parent_activity(activity: &mut AgentActivity, parent: ParentActivity) {
    activity.running_orchestrated_runs += parent.busy_runs;
    if let Some(last) = parent.last_active_at {
        activity.last_active_at = activity.last_active_at.max(last);
    }
}
