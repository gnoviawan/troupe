//! Relay side of native subagent requests that outlive their chat's turn.

use serde_json::Value;

use super::WsRelaySink;
use crate::acp::AgentId;

impl WsRelaySink {
    /// Release the tickets that end with a turn of `session_id`, and leave
    /// those of native subagents. Returns the permission, question,
    /// elicitation and MCP install counts.
    pub(super) fn release_ended_turn(
        &self,
        session_id: &str,
        turn_id: Option<&str>,
        agent_id: Option<&AgentId>,
    ) -> [usize; 4] {
        let permissions = self.rendezvous().map_or(0, |rendezvous| match turn_id {
            Some(turn_id) => rendezvous.release_turn(session_id, turn_id, agent_id),
            None => rendezvous.release_turnless(session_id, agent_id),
        });
        let questions = self.question_rendezvous().map_or(0, |rendezvous| {
            rendezvous.release_turn(session_id, agent_id)
        });
        let elicitations = self.elicitations.release_turn(session_id, agent_id);
        let mcp_installs = match agent_id {
            Some(agent_id) => self
                .mcp_installs
                .release_agent_session(session_id, agent_id),
            None => self.mcp_installs.release_session(session_id),
        };
        [permissions, questions, elicitations, mcp_installs]
    }

    /// [`Self::release_turn_tickets`] for a turn end without a turn id.
    pub(super) fn release_turnless_tickets(&self, session_id: &str, agent_id: Option<&AgentId>) {
        let [permissions, questions, elicitations, mcp_installs] =
            self.release_ended_turn(session_id, None, agent_id);
        if permissions + questions + elicitations + mcp_installs > 0 {
            tracing::info!(
                session_id = %crate::logging::redact_session_id(session_id),
                agent_scoped = agent_id.is_some(),
                permissions,
                questions,
                elicitations,
                mcp_installs,
                "released pending approvals after the session ended"
            );
            self.refresh_chat_activity(session_id);
        }
    }

    /// One request the driver ended on its own.
    pub(super) fn release_withdrawn(&self, type_: &str, payload: &Value) {
        let Some(request_id) = payload.get("requestId").and_then(Value::as_str) else {
            return;
        };
        match type_ {
            "permission_resolved" => {
                if let Some(rendezvous) = self.rendezvous() {
                    rendezvous.withdraw(request_id);
                }
            }
            "elicitation_cancelled" => {
                let agent = payload.get("agentId").and_then(Value::as_str);
                let agent = AgentId(agent.unwrap_or_default().to_string());
                self.elicitations.settle(request_id, &agent);
            }
            _ => {}
        }
    }
}
