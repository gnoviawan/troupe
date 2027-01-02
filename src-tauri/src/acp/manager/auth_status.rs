//! The ACP `auth/status_update` notification and its legacy twin
//! `_auth/status_update`. A managed Codex agent's report drops the cached
//! login of its Account, and a Claude agent's goes to `claude_status`. Only the state is read; the display fields (email,
//! workspace) are neither kept nor logged.

use std::sync::Arc;

use serde_json::Value;

use crate::acp::codex_agent::{CodexAgentService, CODEX_ACP_CONFIG_ID};
use crate::acp::config::AgentConfig;
use crate::acp::AgentId;

const METHOD: &str = "auth/status_update";
const LEGACY_METHOD: &str = "_auth/status_update";

#[derive(Debug, Clone)]
pub(super) struct AuthStatusUpdate {
    legacy: bool,
    params: Value,
}

impl agent_client_protocol::JsonRpcMessage for AuthStatusUpdate {
    fn matches_method(method: &str) -> bool {
        method == METHOD || method == LEGACY_METHOD
    }

    fn method(&self) -> &str {
        if self.legacy {
            LEGACY_METHOD
        } else {
            METHOD
        }
    }

    fn to_untyped_message(
        &self,
    ) -> Result<agent_client_protocol::UntypedMessage, agent_client_protocol::Error> {
        agent_client_protocol::UntypedMessage::new(self.method(), &self.params)
    }

    fn parse_message(method: &str, params: &Value) -> Result<Self, agent_client_protocol::Error> {
        if !Self::matches_method(method) {
            return Err(agent_client_protocol::Error::method_not_found());
        }
        Ok(Self {
            legacy: method == LEGACY_METHOD,
            params: params.clone(),
        })
    }
}

impl agent_client_protocol::JsonRpcNotification for AuthStatusUpdate {}

/// Takes the reports of one agent.
pub(super) struct AuthStatusWatch {
    codex: Option<Arc<CodexAgentService>>,
    agent_id: AgentId,
}

impl AuthStatusWatch {
    pub(super) fn new(
        config: &AgentConfig,
        codex: &Arc<CodexAgentService>,
        agent_id: &AgentId,
    ) -> Self {
        let managed = config.config_id.as_deref() == Some(CODEX_ACP_CONFIG_ID);
        Self {
            codex: managed.then(|| Arc::clone(codex)),
            agent_id: agent_id.clone(),
        }
    }

    pub(super) fn deliver(&self, update: &AuthStatusUpdate) {
        use agent_client_protocol::JsonRpcMessage as _;
        if let Some(codex) = &self.codex {
            codex.take_live_login(&self.agent_id, &update.params, update.legacy);
        } else if let Ok(claude) =
            super::claude_status::AuthStatusUpdate::parse_message(update.method(), &update.params)
        {
            super::claude_status::deliver_auth(&self.agent_id, &claude);
        }
    }
}

#[cfg(test)]
#[path = "auth_status_tests.rs"]
mod tests;
