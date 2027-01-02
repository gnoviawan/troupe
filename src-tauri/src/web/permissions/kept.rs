//! Permission tickets that outlive the turn they were raised in: those of
//! native subagents that still work. The turn's `prompt_complete` names them
//! in `keptPermissions`.

use std::collections::VecDeque;

use serde_json::Value;

use super::{PermissionRendezvous, State};
use crate::acp::AgentId;

/// How many kept ids are remembered for a registration that comes late.
const KEPT_MEMORY: usize = 64;

/// The request ids a `prompt_complete` payload keeps open.
pub fn kept_permissions(payload: &Value) -> Vec<String> {
    payload
        .get("keptPermissions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect()
}

#[derive(Default)]
pub(super) struct Kept(VecDeque<String>);

impl Kept {
    pub(super) fn holds(&self, request_id: &str) -> bool {
        self.0.iter().any(|id| id == request_id)
    }

    fn note(&mut self, request_id: &str) {
        if self.holds(request_id) {
            return;
        }
        if self.0.len() == KEPT_MEMORY {
            self.0.pop_front();
        }
        self.0.push_back(request_id.to_string());
    }
}

impl State {
    /// The tickets of `session_id`, with their agents.
    fn tickets_of(&self, session_id: &str) -> Vec<(String, AgentId)> {
        let Some(queue) = self.sessions.get(session_id) else {
            return Vec::new();
        };
        let outstanding = self
            .tickets
            .get(&queue.outstanding)
            .map(|ticket| (queue.outstanding.clone(), ticket.agent_id.clone()));
        let queued = queue
            .queued
            .iter()
            .map(|ticket| (ticket.request_id.clone(), ticket.agent_id.clone()));
        outstanding.into_iter().chain(queued).collect()
    }
}

impl PermissionRendezvous {
    /// [`Self::release_turn`], or [`Self::release_agent_session`] without a
    /// turn id, except for the tickets in `kept`. A kept one whose
    /// registration comes after this is still registered.
    pub fn release_turn_keeping(
        &self,
        session_id: &str,
        turn_id: Option<&str>,
        agent_id: Option<&AgentId>,
        kept: &[String],
    ) -> usize {
        let mut state = self.state.lock();
        if let Some(turn_id) = turn_id {
            state.end_turn(session_id, turn_id);
        }
        for id in kept {
            state.kept.note(id);
        }
        let released: Vec<String> = state
            .tickets_of(session_id)
            .into_iter()
            .filter(|(id, owner)| agent_id.is_none_or(|agent| agent == owner) && !kept.contains(id))
            .map(|(id, _)| id)
            .collect();
        let mut resolved = self.resolved.lock();
        for id in &released {
            state.settle(id);
            resolved.record(id);
        }
        released.len()
    }

    /// The driver ended a request outside a turn end, or someone answered it.
    /// An id that was never registered is remembered, so a late registration
    /// of a kept request does not bring it back.
    pub fn withdraw(&self, request_id: &str) {
        let mut state = self.state.lock();
        let known = state.settle(request_id);
        let late = !known && state.kept.holds(request_id);
        if known || late {
            let mut resolved = self.resolved.lock();
            if !resolved.contains(request_id) {
                resolved.record(request_id);
            }
        }
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
