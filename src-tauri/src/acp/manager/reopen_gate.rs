//! One reopen of a chat at a time, across every agent.
//!
//! A client opens a chat by listing the live agents and adopting the one that
//! holds it, or by spawning an agent and resuming the chat there. When the
//! host moves a chat to a new agent (`claude_limit`), no agent holds the chat
//! between the close on the old agent and the resume on the new one, so a
//! client that looked then would start a second holder. Every reopen holds
//! its chat's gate. A host move holds the gate of the chat it moves until the
//! new agent has accepted its continuation turn, and `list_agents` waits for
//! host moves, so the client finds the new holder.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::{watch, OwnedMutexGuard};

use super::AcpManager;
use crate::acp::config::{AgentId, SessionId};

/// A listing waits at most this long for a host move. A move that takes
/// longer (a wedged spawn) must not stall every client that lists agents.
const LISTING_WAIT: Duration = Duration::from_secs(20);

pub(super) struct ReopenGates {
    gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    host_moves: watch::Sender<usize>,
    /// The chats a host move holds.
    moving: Mutex<HashSet<String>>,
    /// The agents that get a chat's saved options back, by agent and chat.
    restoring: watch::Sender<HashMap<(AgentId, SessionId), Restore>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Restore {
    /// The agent still opens the chat.
    Opening,
    /// The agent has the chat and takes its options one by one.
    Setting,
}

/// Keeps prompts out of a chat until its options are back, ended on drop.
pub(super) struct Restoring {
    key: (AgentId, SessionId),
    gates: Arc<ReopenGates>,
}

impl Restoring {
    /// The agent opened the chat; its options come next.
    pub(super) fn opened(&self) {
        self.gates.restoring.send_modify(|chats| {
            chats.insert(self.key.clone(), Restore::Setting);
        });
    }
}

impl Drop for Restoring {
    fn drop(&mut self) {
        self.gates.restoring.send_modify(|chats| {
            chats.remove(&self.key);
        });
    }
}

impl Default for ReopenGates {
    fn default() -> Self {
        Self {
            gates: Mutex::new(HashMap::new()),
            host_moves: watch::Sender::new(0),
            moving: Mutex::default(),
            restoring: watch::Sender::default(),
        }
    }
}

impl ReopenGates {
    async fn hold(self: &Arc<Self>, session_id: &str) -> HeldChat {
        let gate = Arc::clone(self.gates.lock().entry(session_id.to_string()).or_default());
        let guard = gate.lock_owned().await;
        HeldChat {
            session_id: session_id.to_string(),
            gates: Arc::clone(self),
            guard: Some(guard),
        }
    }
}

/// The reopen gate of one chat, released on drop.
pub(crate) struct HeldChat {
    session_id: String,
    gates: Arc<ReopenGates>,
    guard: Option<OwnedMutexGuard<()>>,
}

impl Drop for HeldChat {
    fn drop(&mut self) {
        drop(self.guard.take());
        let mut gates = self.gates.gates.lock();
        // Waiters clone the gate under this lock, so a count of one means the
        // map holds the last reference.
        if gates
            .get(&self.session_id)
            .is_some_and(|gate| Arc::strong_count(gate) == 1)
        {
            gates.remove(&self.session_id);
        }
    }
}

/// The chat the host is moving to a new agent. Reopens of it by anyone else
/// wait until it drops.
pub struct HostMove {
    chat: Option<HeldChat>,
    gates: Arc<ReopenGates>,
}

impl HostMove {
    #[must_use]
    pub fn holds(&self, session_id: &SessionId) -> bool {
        self.chat
            .as_ref()
            .is_some_and(|chat| chat.session_id == session_id.0)
    }
}

impl Drop for HostMove {
    fn drop(&mut self) {
        if let Some(chat) = self.chat.take() {
            self.gates.moving.lock().remove(&chat.session_id);
        }
        self.gates.host_moves.send_modify(|moves| *moves -= 1);
    }
}

impl AcpManager {
    /// Called before the reopen is sent, so no prompt fits between the end of
    /// the reopen in the driver and the first option.
    pub(super) fn begin_restoring(&self, agent_id: &AgentId, session_id: &SessionId) -> Restoring {
        let key = (agent_id.clone(), session_id.clone());
        self.reopen_gates.restoring.send_modify(|chats| {
            chats.insert(key.clone(), Restore::Opening);
        });
        Restoring {
            key,
            gates: Arc::clone(&self.reopen_gates),
        }
    }

    /// Wait until the chat's options are back on the agent. While the agent
    /// still opens the chat a prompt is refused, as the driver does then.
    pub(super) async fn options_restored(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> Result<(), String> {
        let key = (agent_id.clone(), session_id.clone());
        let mut restoring = self.reopen_gates.restoring.subscribe();
        if restoring.borrow().get(&key) == Some(&Restore::Opening) {
            return Err(format!("ACP_TURN_IN_PROGRESS: session {}", session_id.0));
        }
        // The sender lives in `self`, so this cannot fail.
        let _ = restoring.wait_for(|chats| !chats.contains_key(&key)).await;
        Ok(())
    }

    /// The chat's gate, unless `moving` already holds it.
    pub(super) async fn hold_unless_moving(
        &self,
        moving: Option<&HostMove>,
        session_id: &SessionId,
    ) -> Option<HeldChat> {
        match moving {
            Some(moving) if moving.holds(session_id) => None,
            _ => Some(self.reopen_gates.hold(&session_id.0).await),
        }
    }

    /// Start moving `session_id` to a new agent. Waits for a reopen of it
    /// that is in flight.
    pub async fn begin_host_move(&self, session_id: &SessionId) -> HostMove {
        self.reopen_gates
            .host_moves
            .send_modify(|moves| *moves += 1);
        let mut moving = HostMove {
            chat: None,
            gates: Arc::clone(&self.reopen_gates),
        };
        moving.chat = Some(self.reopen_gates.hold(&session_id.0).await);
        self.reopen_gates.moving.lock().insert(session_id.0.clone());
        moving
    }

    /// Whether the host is moving `session_id` to a new agent now.
    pub(crate) fn is_host_moving(&self, session_id: &str) -> bool {
        self.reopen_gates.moving.lock().contains(session_id)
    }

    /// Waits until no reopen and no host move holds `session_id`.
    pub(crate) async fn host_move_over(&self, session_id: &str) {
        drop(self.reopen_gates.hold(session_id).await);
    }

    /// Wait until no host move is running, so a listing shows where each
    /// moved chat now lives.
    pub(super) async fn host_moves_settled(&self) {
        let mut moves = self.reopen_gates.host_moves.subscribe();
        if tokio::time::timeout(LISTING_WAIT, moves.wait_for(|moves| *moves == 0))
            .await
            .is_err()
        {
            log::warn!(
                "[acp] agent listing waited {LISTING_WAIT:?} for a host move of a chat; listed anyway"
            );
        }
    }
}

#[cfg(test)]
#[path = "reopen_gate_tests.rs"]
mod tests;
