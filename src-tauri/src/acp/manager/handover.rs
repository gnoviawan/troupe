//! One live holder per chat (#3501). A chat that reopens on a new agent while
//! an idle one still holds it would leave two processes on one transcript, so
//! the host closes the old agent's copy once the new agent has the chat.

use std::time::Duration;

use super::*;

/// How long a reopen waits for one old agent to close its copy. The reopen
/// itself already succeeded, so a wedged agent must not hold its answer.
const COPY_CLOSE_WAIT: Duration = Duration::from_secs(5);

impl AcpManager {
    /// The live agents other than `agent_id` whose driver holds the chat.
    /// Ownership comes from the drivers, the authoritative source.
    pub(super) async fn other_holders(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> Vec<AgentId> {
        let mut holders = Vec::new();
        for agent in self.list_agents() {
            if agent == *agent_id {
                continue;
            }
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

    /// The chat reopened on `agent_id`: close the copy of every idle agent
    /// that holds it too. Commands such an agent left running stop with its copy, and
    /// its clients are told. Returns the agents that still hold the chat.
    pub(super) async fn close_left_copies(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> Vec<AgentId> {
        let mut still_holding = Vec::new();
        for old in self.other_holders(agent_id, session_id).await {
            if !self.close_left_copy(agent_id, &old, session_id).await {
                still_holding.push(old);
            }
        }
        still_holding
    }

    /// Whether `old` no longer holds the chat.
    async fn close_left_copy(
        &self,
        agent_id: &AgentId,
        old: &AgentId,
        session_id: &SessionId,
    ) -> bool {
        let chat = crate::logging::redact_session_id(&session_id.0);
        // A close by the agent that owns the chat's history ends the chat;
        // only one that comes second to `agent_id` closes a mere copy.
        let is_copy = self
            .persistence
            .as_ref()
            .is_some_and(|persistence| persistence.held_by_another(&session_id.0, &old.0));
        if !is_copy {
            return false;
        }
        if let Some(work) = self.unfinished_work(old, session_id).await {
            log::info!(
                "[acp] chat {chat} reopened on agent {agent_id}; agent {old} keeps its copy: {work}"
            );
            return false;
        }
        let close = self.close_session_keeping_recipe(old, session_id.clone());
        match tokio::time::timeout(COPY_CLOSE_WAIT, close).await {
            Ok(Ok(())) => {
                log::info!(
                    "[acp] chat {chat} reopened on agent {agent_id}; closed the copy of agent {old}"
                );
                true
            }
            Ok(Err(error)) => {
                log::warn!("[acp] agent {old} did not close its copy of chat {chat}: {error}");
                false
            }
            Err(_) => {
                log::warn!(
                    "[acp] agent {old} did not close its copy of chat {chat} within {COPY_CLOSE_WAIT:?}"
                );
                false
            }
        }
    }

    /// Work of `agent` that closing its copy of the chat would lose. Unknown
    /// counts as work. Commands left in the background do not: the reopened
    /// chat already records them as stopped.
    async fn unfinished_work(
        &self,
        agent: &AgentId,
        session_id: &SessionId,
    ) -> Option<&'static str> {
        if self
            .is_turn_active(agent, session_id.clone())
            .await
            .unwrap_or(true)
        {
            return Some("a turn runs there");
        }
        let Ok(activity) = self.agent_activity(agent).await else {
            return Some("its activity is unknown");
        };
        if activity.running_subagents > 0 || activity.running_orchestrated_runs > 0 {
            return Some("its subagents still run");
        }
        if activity.unprompted_sessions > 0 {
            return Some("it works on its own");
        }
        (activity.pending_permissions + activity.pending_questions + activity.pending_elicitations
            > 0)
        .then_some("it waits for an answer")
    }
}

#[cfg(test)]
#[path = "handover_tests.rs"]
mod tests;
