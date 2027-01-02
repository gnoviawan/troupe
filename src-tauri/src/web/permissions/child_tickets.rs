//! Tickets of native subagent requests, which outlive their chat's turn
//! (`crate::acp::session::child_requests`). The driver announces the end of
//! each one, so a turn end leaves them.

use super::{PermissionRendezvous, State};
use crate::acp::session::child_requests::outlives_turn;
use crate::acp::AgentId;

impl State {
    /// Drop the tickets of `session_id` that end with its turn: those of
    /// `agent_id`, or of every agent. Returns the ids.
    pub(super) fn release_turn_scoped(
        &mut self,
        session_id: &str,
        agent_id: Option<&AgentId>,
    ) -> Vec<String> {
        self.release(session_id, |ticket| {
            agent_id.is_none_or(|id| *id == ticket.agent_id) && !outlives_turn(&ticket.request)
        })
    }
}

impl PermissionRendezvous {
    /// [`Self::release_turn`] for a turn end that names no turn.
    pub fn release_turnless(&self, session_id: &str, agent_id: Option<&AgentId>) -> usize {
        let mut state = self.state.lock();
        let released = state.release_turn_scoped(session_id, agent_id);
        let mut resolved = self.resolved.lock();
        for id in &released {
            resolved.record(id);
        }
        released.len()
    }

    /// The driver withdrew `request_id`. Only a child request's ticket goes:
    /// any other is settled by whoever answered it.
    pub fn withdraw(&self, request_id: &str) {
        let mut state = self.state.lock();
        let child = state
            .ticket(request_id)
            .is_some_and(|(_, ticket)| outlives_turn(&ticket.request));
        if child && state.settle(request_id) {
            self.resolved.lock().record(request_id);
        }
    }
}

#[cfg(test)]
#[path = "child_tickets_tests.rs"]
mod tests;
