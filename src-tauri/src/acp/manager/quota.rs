//! The ACP `quota/status_update` notification. The Codex adapter sends it when
//! Codex reports a change of the plan limits. This SDK has no type for it.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::acp::codex_agent::CodexAgentService;
use crate::acp::events;
use crate::acp::AgentId;
use crate::web::EventSink;

const METHOD: &str = "quota/status_update";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct QuotaStatusUpdate(pub(super) Value);

impl agent_client_protocol::JsonRpcMessage for QuotaStatusUpdate {
    fn matches_method(method: &str) -> bool {
        method == METHOD
    }

    fn method(&self) -> &str {
        METHOD
    }

    fn to_untyped_message(
        &self,
    ) -> Result<agent_client_protocol::UntypedMessage, agent_client_protocol::Error> {
        agent_client_protocol::UntypedMessage::new(METHOD, &self.0)
    }

    fn parse_message(
        method: &str,
        params: &impl Serialize,
    ) -> Result<Self, agent_client_protocol::Error> {
        if method != METHOD {
            return Err(agent_client_protocol::Error::method_not_found());
        }
        agent_client_protocol::util::json_cast_params(params)
    }
}

impl agent_client_protocol::JsonRpcNotification for QuotaStatusUpdate {}

/// Count the report for the agent's Account, and tell every client when the
/// Account's usage changed.
pub(super) fn deliver_quota(
    codex: &CodexAgentService,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    update: &QuotaStatusUpdate,
) {
    if let Some(usage) = codex.take_live_quota(agent_id, &update.0) {
        events::fan_out(
            sinks,
            None,
            events::EVENT_CODEX_USAGE_UPDATE,
            &json!({ "usage": usage }),
        );
    }
}

#[cfg(test)]
#[path = "quota_tests.rs"]
mod tests;
