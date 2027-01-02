//! What removing a Codex Account needs to know about running agents. The
//! stop itself is `AcpManager::remove_codex_account`.

use std::collections::HashSet;

use super::login_cache::LoginCache;
use super::CodexAgentService;
use crate::acp::codex_accounts::BUILTIN_ACCOUNT_ID;
use crate::acp::AgentId;

/// Login and removal bookkeeping of [`CodexAgentService`].
#[derive(Default)]
pub(super) struct AuthBook {
    pub(super) logins: LoginCache,
    /// Accounts whose removal runs: no new agent may stay on them.
    removing: parking_lot::Mutex<HashSet<String>>,
    /// One removal at a time.
    removal_gate: tokio::sync::Mutex<()>,
}

/// Marks one Account as being removed until dropped.
pub(crate) struct Removal<'a> {
    service: &'a CodexAgentService,
    account_id: String,
    _gate: tokio::sync::MutexGuard<'a, ()>,
}

impl Drop for Removal<'_> {
    fn drop(&mut self) {
        self.service.auth.removing.lock().remove(&self.account_id);
    }
}

impl CodexAgentService {
    /// Begin removing `account_id`. `None` when there is nothing to stop for:
    /// the built-in Account, an unknown one, or a host without Accounts.
    /// [`Self::remove_account`] then answers as before.
    pub(crate) async fn begin_removal(&self, account_id: &str) -> Option<Removal<'_>> {
        if account_id == BUILTIN_ACCOUNT_ID || self.profile_store.is_none() {
            return None;
        }
        let gate = self.auth.removal_gate.lock().await;
        if !matches!(self.has_account(account_id), Ok(true)) {
            return None;
        }
        self.auth.removing.lock().insert(account_id.to_string());
        Some(Removal {
            service: self,
            account_id: account_id.to_string(),
            _gate: gate,
        })
    }

    /// The running agents recorded on `account_id`.
    pub(crate) fn live_agents_on(&self, account_id: &str) -> Vec<AgentId> {
        self.live_agents
            .lock()
            .iter()
            .filter(|(_, held)| held.as_str() == account_id)
            .map(|(agent, _)| agent.clone())
            .collect()
    }

    /// Whether a just recorded agent must stop because its Account is being
    /// removed or is gone. A removal marks the Account before it lists the
    /// agents, and a spawn records its agent before it asks this, so one of
    /// the two sees the other.
    pub(crate) fn agent_account_leaving(&self, agent_id: &AgentId) -> bool {
        let Some(account_id) = self.live_agents.lock().get(agent_id).cloned() else {
            return false;
        };
        if account_id == BUILTIN_ACCOUNT_ID || self.profile_store.is_none() {
            return false;
        }
        self.auth.removing.lock().contains(&account_id)
            || matches!(self.has_account(&account_id), Ok(false))
    }
}

#[cfg(test)]
#[path = "removal_tests.rs"]
mod tests;
