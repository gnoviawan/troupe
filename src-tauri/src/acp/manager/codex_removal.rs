//! Removing a Codex Account while agents run on it. A running agent keeps
//! its credentials in memory, so every agent recorded on the Account stops
//! before the logout and the deletion.

use std::sync::Arc;

use super::{AcpManager, SpawnOutcome};
use crate::acp::codex_accounts::RemovedAccount;
use crate::acp::codex_agent::CODEX_ACP_CONFIG_ID;
use crate::acp::AgentId;

const REMOVED_WHILE_STARTING: &str =
    "The Codex account was removed while the agent started. Try again.";

impl AcpManager {
    /// Stop every agent on `account_id`, then sign it out and remove it. The
    /// agents' stop is announced before this returns, so a client that
    /// restarts its chats on the reply finds them stopped and the Account
    /// gone. The removal finishes even when the caller stops waiting.
    pub async fn remove_codex_account(
        self: &Arc<Self>,
        account_id: &str,
    ) -> Result<RemovedAccount, String> {
        let acp = Arc::clone(self);
        let account_id = account_id.to_string();
        tokio::spawn(async move { acp.stop_and_remove_codex_account(&account_id).await })
            .await
            .unwrap_or_else(|error| {
                log::error!("[codex-accounts] removal task failed: {error}");
                Err("Could not remove the Codex account".to_string())
            })
    }

    async fn stop_and_remove_codex_account(
        &self,
        account_id: &str,
    ) -> Result<RemovedAccount, String> {
        let Some(removal) = self.codex_agent.begin_removal(account_id).await else {
            return self.codex_agent.remove_account(account_id).await;
        };
        self.stop_codex_agents_on(account_id).await;
        let removed = self.codex_agent.remove_account(account_id).await;
        if removed.is_ok() {
            self.stop_codex_agents_on(account_id).await;
        } else {
            log::warn!("[codex-accounts] removal failed after its agents stopped");
        }
        drop(removal);
        removed
    }

    async fn stop_codex_agents_on(&self, account_id: &str) {
        let agents = self.codex_agent.live_agents_on(account_id);
        if agents.is_empty() {
            return;
        }
        log::info!(
            "[codex-accounts] stopping {} agent(s) of an account being removed",
            agents.len()
        );
        futures::future::join_all(agents.iter().map(|agent| async move {
            if let Err(error) = self.kill(agent).await {
                log::warn!("[codex-accounts] could not stop agent {agent}: {error}");
            }
            self.codex_agent.forget_live_agent(agent);
        }))
        .await;
    }

    /// After a spawn recorded its agent: stop it when its Account was removed
    /// while it started.
    pub(super) async fn admit_codex_agent(&self, agent_id: &AgentId) -> Result<(), String> {
        if !self.codex_agent.agent_account_leaving(agent_id) {
            return Ok(());
        }
        log::warn!(
            "[codex-accounts] agent {agent_id} started on an account that is being removed; stopping it"
        );
        let _ = self.kill(agent_id).await;
        self.codex_agent.forget_live_agent(agent_id);
        Err(REMOVED_WHILE_STARTING.to_string())
    }

    /// Record a sign-in agent on its Account, so a removal stops it too.
    pub(super) async fn admit_codex_sign_in(
        &self,
        outcome: SpawnOutcome,
        account_id: &str,
    ) -> Result<SpawnOutcome, String> {
        {
            // Under the `agents` lock, as `record_agent_launch` does.
            let agents = self.agents.lock();
            if agents.contains_key(&outcome.agent_id) {
                self.codex_agent
                    .note_sign_in_agent(&outcome.agent_id, account_id);
            }
        }
        self.admit_codex_agent(&outcome.agent_id).await?;
        Ok(outcome)
    }

    /// Whether `agent_id` is the managed Codex agent.
    pub(super) fn is_managed_codex(&self, agent_id: &AgentId) -> bool {
        self.agent_config_id(agent_id).as_deref() == Some(CODEX_ACP_CONFIG_ID)
    }

    /// Pass `result` of a sign-in or logout on, after the cached login of a
    /// Codex agent is dropped. The caller lists the Accounts next.
    pub(super) fn codex_login_settled<T>(&self, agent_id: &AgentId, managed: bool, result: T) -> T {
        if managed {
            self.codex_agent.agent_login_changed(agent_id);
        }
        result
    }
}

#[cfg(test)]
#[path = "codex_removal_tests.rs"]
mod tests;
