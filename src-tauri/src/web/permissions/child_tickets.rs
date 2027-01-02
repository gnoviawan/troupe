//! Tickets of native subagent requests, which outlive their chat's turn
//! (`crate::acp::session::child_requests`). The driver announces the end of
//! each one, so a turn end leaves them.

use serde_json::Value;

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
        let Some(queue) = self.sessions.get_mut(session_id) else {
            return Vec::new();
        };
        let ends = |agent: &AgentId, request: &Value| {
            agent_id.is_none_or(|id| id == agent) && !outlives_turn(request)
        };
        let mut ids = Vec::new();
        queue.queued.retain(|ticket| {
            let ended = ends(&ticket.agent_id, &ticket.request);
            if ended {
                ids.push(ticket.request_id.clone());
            }
            !ended
        });
        let outstanding = queue.outstanding.clone();
        if self
            .tickets
            .get(&outstanding)
            .is_some_and(|ticket| ends(&ticket.agent_id, &ticket.request))
        {
            self.settle(&outstanding);
            ids.push(outstanding);
        }
        ids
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
        let child = match state.tickets.get(request_id) {
            Some(ticket) => outlives_turn(&ticket.request),
            None => state
                .sessions
                .values()
                .flat_map(|queue| queue.queued.iter())
                .any(|ticket| ticket.request_id == request_id && outlives_turn(&ticket.request)),
        };
        if child && state.settle(request_id) {
            self.resolved.lock().record(request_id);
        }
    }
}

#[cfg(test)]
#[path = "child_tickets_tests.rs"]
mod tests;
