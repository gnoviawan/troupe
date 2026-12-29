//! Ending one chat for good while other chats may run on the same agent.

use super::*;

impl AcpManager {
    /// Take `session_id` off every agent that holds it. An agent that holds no
    /// other chat is stopped; on one that does, only this session ends, with
    /// its turn. Answers whether no agent holds it any more: one that cannot
    /// close a session keeps it, idle, until it stops.
    pub(crate) async fn end_chat(&self, session_id: &str) -> bool {
        let chat = SessionId::new(session_id);
        let mut is_free = true;
        for agent in self.list_agents() {
            if self.owns_session(&agent, chat.clone()).await != Ok(true) {
                continue;
            }
            if !self.holds_another_chat(&agent, session_id).await {
                let _ = self.kill(&agent).await;
                continue;
            }
            if let Err(error) = self.close_session(&agent, chat.clone()).await {
                log::warn!(
                    "[acp] {agent} did not close session {}: {error}",
                    crate::logging::redact_session_id(session_id)
                );
                let _ = self.cancel_prompt(&agent, chat.clone()).await;
            }
            is_free &= self.owns_session(&agent, chat.clone()).await != Ok(true);
        }
        is_free
    }

    /// Whether `agent` holds a chat that is not `session_id`.
    pub(crate) async fn holds_another_chat(&self, agent: &AgentId, session_id: &str) -> bool {
        let held = self.agent_session_ids(agent).await;
        held.is_ok_and(|held| held.iter().any(|other| other != session_id))
    }
}
