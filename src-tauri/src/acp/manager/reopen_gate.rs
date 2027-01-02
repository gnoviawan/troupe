//! One reopen of a chat at a time, across every agent.
//!
//! A client opens a chat by listing the live agents and adopting the one that
//! holds it, or by spawning an agent and resuming the chat there. When the
//! host moves a chat to a new agent (`claude_limit`), no agent holds the chat
//! between the close on the old agent and the resume on the new one, so a
//! client that looked then would start a second holder. Every reopen holds
//! its chat's gate. A host move holds the gate of the chat it moves until the
//! new agent has accepted its continuation turn, and `list_agents` waits for
//! host moves, so the client finds the new holder. It does not wait for the
//! reopen of a crew member's chat in a group: these are many, and what a person
//! opens is nearly always another chat.
//!
//! The host also reopens a chat in place, on the agent that has it, before a
//! turn. That cannot hold the gate: a host move holds it until this turn has
//! started. So every reopen also marks its chat, and an agent does not reopen a
//! chat while another one does ([`ReopenMark`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::Value;
use tokio::sync::{watch, OwnedMutexGuard};

use super::{session_reopen_timeout, AcpManager};
use crate::acp::config::{AgentId, SessionId};

/// A listing waits at most this long for a host move. A move that takes
/// longer (a wedged spawn) must not stall every client that lists agents.
const LISTING_WAIT: Duration = Duration::from_secs(20);

/// Prefix of the refusal of a reopen in place: another agent takes the chat.
pub(super) const ACP_CHAT_MOVING: &str = "ACP_CHAT_MOVING";

pub(super) struct ReopenGates {
    gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    host_moves: watch::Sender<usize>,
    /// The chats a host move holds.
    moving: Mutex<HashSet<String>>,
    /// The agents that get a chat's saved options back, by agent and chat.
    restoring: watch::Sender<HashMap<(AgentId, SessionId), Restore>>,
    reopening: watch::Sender<Reopening>,
}

/// The reopens that are not over.
#[derive(Default)]
struct Reopening {
    last_id: u64,
    all: Vec<MarkedReopen>,
}

struct MarkedReopen {
    id: u64,
    agent: AgentId,
    chat: SessionId,
    /// On the agent that has the chat. Otherwise the agent takes the chat.
    in_place: bool,
    picks: Picks,
}

/// The options that were set in a chat while its agent reopens it in place, the
/// oldest first, each by its id. The agent may start the session anew without
/// them.
#[derive(Clone, Default)]
pub(super) struct Picks(Arc<Mutex<Vec<(String, Value)>>>);

impl Picks {
    pub(super) fn all(&self) -> Vec<(String, Value)> {
        self.0.lock().clone()
    }
}

impl Reopening {
    /// Whether an agent other than `agent` reopens `chat`, in place or to take
    /// it.
    fn elsewhere(&self, agent: &AgentId, chat: &SessionId, in_place: bool) -> bool {
        self.all.iter().any(|reopen| {
            reopen.in_place == in_place && reopen.chat == *chat && reopen.agent != *agent
        })
    }
}

/// An agent reopens a chat, until this drops. It goes to the driver with the
/// reopen, so a caller that stops waiting does not end it. A reopen that takes
/// the chat ends once the host closed the copies of the other agents.
pub(super) struct ReopenMark {
    id: u64,
    in_place: bool,
    gates: Arc<ReopenGates>,
    /// Those of a reopen in place.
    pub(super) picks: Picks,
    /// The values the request asks the agent to open the chat with.
    initial: std::sync::OnceLock<super::initial_options::InitialOptions>,
}

static NO_INITIAL: super::initial_options::InitialOptions =
    super::initial_options::InitialOptions::none();

impl ReopenMark {
    pub(super) fn is_in_place(&self) -> bool {
        self.in_place
    }

    pub(super) fn set_initial(&self, initial: super::initial_options::InitialOptions) {
        let _ = self.initial.set(initial);
    }

    pub(super) fn initial(&self) -> &super::initial_options::InitialOptions {
        self.initial.get().unwrap_or(&NO_INITIAL)
    }
}

impl Drop for ReopenMark {
    fn drop(&mut self) {
        self.gates.reopening.send_modify(|reopening| {
            reopening.all.retain(|reopen| reopen.id != self.id);
        });
    }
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
            reopening: watch::Sender::default(),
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

    /// Mark a reopen of `chat` on `agent`, in one step with the check that no
    /// other agent takes the chat, which only one in place needs.
    fn mark(
        self: &Arc<Self>,
        agent: &AgentId,
        chat: &SessionId,
        in_place: bool,
    ) -> Result<ReopenMark, String> {
        let mut marked = None;
        let picks = Picks::default();
        self.reopening.send_modify(|reopening| {
            if in_place && reopening.elsewhere(agent, chat, false) {
                return;
            }
            reopening.last_id += 1;
            reopening.all.push(MarkedReopen {
                id: reopening.last_id,
                agent: agent.clone(),
                chat: chat.clone(),
                in_place,
                picks: picks.clone(),
            });
            marked = Some(reopening.last_id);
        });
        let refused = || format!("{ACP_CHAT_MOVING}: another agent opens session {}", chat.0);
        Ok(ReopenMark {
            id: marked.ok_or_else(refused)?,
            in_place,
            gates: Arc::clone(self),
            picks,
            initial: std::sync::OnceLock::new(),
        })
    }

    /// `agent` took `value` for the option `id` of `chat`. Answers whether the
    /// host reopens the chat there now, which may undo that. The driver asks, in
    /// one step with the agent's answer.
    pub(super) fn note_pick(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        id: &str,
        value: &Value,
    ) -> bool {
        let reopening = self.reopening.borrow();
        let mut found = false;
        for reopen in &reopening.all {
            if reopen.in_place && reopen.agent == *agent && reopen.chat == *chat {
                let mut picks = reopen.picks.0.lock();
                picks.push((id.to_string(), value.clone()));
                found = true;
            }
        }
        found
    }

    /// `agent` closed `chat`, so its reopen in place, if one still runs, keeps
    /// no other agent from the chat. The driver closes the chat again should the
    /// agent finish it.
    pub(super) fn closed_on(&self, agent: &AgentId, chat: &SessionId) {
        self.reopening.send_modify(|reopening| {
            reopening.all.retain(|reopen| {
                !(reopen.in_place && reopen.agent == *agent && reopen.chat == *chat)
            });
        });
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
    /// Whether a listing waits for it.
    is_listed: bool,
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
        if self.is_listed {
            self.gates.host_moves.send_modify(|moves| *moves -= 1);
        }
    }
}

impl AcpManager {
    /// `agent_id` reopens the chat it has. Refused while another agent takes the
    /// chat, or both would have it.
    pub(super) fn begin_in_place(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> Result<ReopenMark, String> {
        self.reopen_gates.mark(agent_id, session_id, true)
    }

    /// `agent_id` takes the chat. Waits for a reopen in place on another agent:
    /// that one would count as busy and keep its copy. Not longer than the agent
    /// has to answer it.
    pub(super) async fn begin_taking(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> Result<Arc<ReopenMark>, String> {
        let mark = Arc::new(self.reopen_gates.mark(agent_id, session_id, false)?);
        let mut reopening = self.reopen_gates.reopening.subscribe();
        let over = reopening.wait_for(|all| !all.elsewhere(agent_id, session_id, true));
        if tokio::time::timeout(session_reopen_timeout(), over)
            .await
            .is_err()
        {
            log::warn!(
                "[acp] agent {agent_id} opens chat {} although another one still reopens it",
                crate::logging::redact_session_id(&session_id.0)
            );
        }
        Ok(mark)
    }

    #[cfg(test)]
    pub(crate) fn is_reopening(&self, session_id: &SessionId) -> bool {
        let reopening = self.reopen_gates.reopening.borrow();
        reopening
            .all
            .iter()
            .any(|reopen| reopen.chat == *session_id)
    }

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
    pub(crate) async fn options_restored(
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
        self.begin_move(session_id, true).await
    }

    /// [`Self::begin_host_move`] that no listing waits for.
    pub(crate) async fn begin_unlisted_move(&self, session_id: &SessionId) -> HostMove {
        self.begin_move(session_id, false).await
    }

    async fn begin_move(&self, session_id: &SessionId, is_listed: bool) -> HostMove {
        if is_listed {
            self.reopen_gates
                .host_moves
                .send_modify(|moves| *moves += 1);
        }
        let mut moving = HostMove {
            chat: None,
            is_listed,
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
