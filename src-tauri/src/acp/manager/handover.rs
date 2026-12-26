//! One live holder per chat (#3501). A chat that reopens on a new agent while
//! an idle one still holds it would leave two processes on one transcript, so
//! the host closes the old agent's copy once the new agent has the chat.

use std::time::Duration;

use futures::future::join_all;
use tokio::time::{timeout_at, Instant};

use super::launch::LeftCopy;
use super::*;
use crate::acp::orchestrator::RunId;

/// How long a reopen waits for the old agents, all of them and every question
/// to them included. The reopen itself already succeeded and holds the chat's
/// gate, so a wedged agent must not hold its answer.
const HANDOVER_WAIT: Duration = Duration::from_secs(5);

impl AcpManager {
    /// The live agents other than `agent_id` whose driver holds the chat.
    /// Ownership comes from the drivers, the authoritative source.
    pub(super) async fn other_holders(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> Vec<AgentId> {
        let mut holders = Vec::new();
        for agent in self.other_agents(agent_id) {
            match self.owns_session(&agent, session_id.clone()).await {
                Ok(true) => holders.push(agent),
                Ok(false) => {}
                // It vanished mid-query (crash, kill): it holds nothing now.
                Err(error) => {
                    log::debug!("[acp] ownership query failed for agent {agent}: {error}");
                }
            }
        }
        holders
    }

    fn other_agents(&self, agent_id: &AgentId) -> Vec<AgentId> {
        let mut agents = self.list_agents();
        agents.retain(|agent| agent != agent_id);
        agents
    }

    /// The chat reopened on `agent_id`: find the agents that hold it too and
    /// keep their launch recipes. Called before the chat's own is replaced.
    pub(super) async fn keep_left_recipes(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> LeftCopies {
        let deadline = Instant::now() + HANDOVER_WAIT;
        let asked = self.other_agents(agent_id).into_iter().map(|agent| async {
            let owns = timeout_at(deadline, self.owns_session(&agent, session_id.clone())).await;
            // No answer in time: it may hold the chat, so its recipe is kept.
            (!matches!(owns, Ok(Ok(false) | Err(_)))).then_some(agent)
        });
        let holders: Vec<AgentId> = join_all(asked).await.into_iter().flatten().collect();
        self.keep_earlier_recipes(session_id, &holders);
        LeftCopies { holders, deadline }
    }

    /// Close the copy of every idle agent among `left`; its recipe goes with
    /// it. Commands such an agent left running stop too, and its clients are
    /// told.
    pub(super) async fn close_left_copies(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
        left: LeftCopies,
    ) {
        let closing = left
            .holders
            .iter()
            .map(|old| self.close_left_copy(agent_id, old, session_id, left.deadline));
        join_all(closing).await;
    }

    async fn close_left_copy(
        &self,
        agent_id: &AgentId,
        old: &AgentId,
        session_id: &SessionId,
        deadline: Instant,
    ) {
        let chat = crate::logging::redact_session_id(&session_id.0);
        // A close by the agent that owns the chat's history ends the chat;
        // only one that comes second to `agent_id` closes a mere copy.
        let is_copy = self
            .persistence
            .as_ref()
            .is_some_and(|persistence| persistence.held_by_another(&session_id.0, &old.0));
        if !is_copy {
            return;
        }
        // The driver knows its own work and checks that itself, in one step
        // with the close; the orchestrator's runs live elsewhere.
        let kept = match timeout_at(deadline, self.agent_activity(old)).await {
            Ok(Ok(activity)) if activity.running_orchestrated_runs == 0 => None,
            Ok(Ok(_)) => Some("its subagents still run"),
            Ok(Err(_)) | Err(_) => Some("its activity is unknown"),
        };
        if let Some(work) = kept {
            log::info!(
                "[acp] chat {chat} reopened on agent {agent_id}; agent {old} keeps its copy: {work}"
            );
            return;
        }
        let closing = match self.start_idle_close(old, session_id) {
            Ok(closing) => closing,
            Err(error) => {
                log::warn!("[acp] agent {old} cannot close its copy of chat {chat}: {error}");
                return;
            }
        };
        // In a task of its own: a close that outlasts the wait, or a subagent
        // that is slow to stop, is still seen through.
        let settled = tokio::spawn(settle_close(closing, session_id.clone(), old.clone()));
        match timeout_at(deadline, settled).await {
            Ok(Ok(true)) => self.release_session_tickets(&session_id.0, Some(old)),
            Ok(_) => {}
            Err(_) => log::warn!("[acp] agent {old} is slow to close its copy of chat {chat}"),
        }
    }

    /// Ask `old` to close its copy, which it refuses while it works on it.
    fn start_idle_close(&self, old: &AgentId, session_id: &SessionId) -> Result<Closing, String> {
        gate_close_session(&self.capabilities(old)?)?;
        let runs = LeftRuns::default();
        let (reply, closing) = oneshot::channel();
        let command = AcpCommand::CloseSession {
            session_id: session_id.clone(),
            only_idle: Some(LeftCopy {
                agents: Arc::clone(&self.agents),
                current: Arc::clone(&self.recipes),
                earlier: Arc::clone(&self.earlier_recipes),
                runs: Arc::clone(&runs),
            }),
            reply,
        };
        self.command_tx(old)?
            .send(command)
            .map_err(|_| "agent thread is no longer running".to_string())?;
        Ok((closing, runs))
    }
}

/// The runs the closing agent had under the chat, filled by its driver.
type LeftRuns = Arc<Mutex<Vec<RunId>>>;
type Closing = (oneshot::Receiver<Result<(), String>>, LeftRuns);

/// The agents a chat left, and how long its reopen still waits for them.
pub(super) struct LeftCopies {
    holders: Vec<AgentId>,
    deadline: Instant,
}

/// Wait for the close and stop what `old` started under the chat. Returns
/// whether the copy closed.
async fn settle_close((closing, runs): Closing, session_id: SessionId, old: AgentId) -> bool {
    let chat = crate::logging::redact_session_id(&session_id.0);
    match closing.await {
        Ok(Ok(())) => log::info!("[acp] agent {old} closed its copy of chat {chat}"),
        Ok(Err(error)) => {
            log::info!("[acp] agent {old} keeps its copy of chat {chat}: {error}");
            return false;
        }
        Err(_) => {
            log::debug!("[acp] agent {old} stopped while it closed its copy");
            return false;
        }
    }
    if let Some(engine) = crate::acp::orchestrator::installed() {
        let runs = std::mem::take(&mut *runs.lock());
        engine.stop_left_runs(&session_id.0, &old, runs).await;
    }
    true
}

#[cfg(test)]
#[path = "handover_tests.rs"]
mod tests;
