//! How many agents may be open for the chats that are not personal. Each such
//! chat has an agent of its own, so a member in five groups would hold five.
//! Past the limit the one that is idle the longest is closed before another
//! starts; its chat reopens with its session at the next turn. Nothing at work
//! is ever closed: when no agent is idle, the turn waits for a free place.
//!
//! The personal chats do not count and are never closed for this. Nor does a
//! person wait: a chat a client opens on its own agent counts, and the host
//! makes up for it the next time.
//!
//! These agents are also closed after [`IDLE_WINDOW`] by the reaper
//! (`crate::web::agent_reaper`), which knows what idle is.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::model::MemberId;
use super::place::Place;
use super::seats::{Seat, Stand};
use super::store::CrewStore;
use crate::acp::config::AgentId;
use crate::acp::AcpManager;
use crate::web::agent_reaper::close_if_idle;

/// How long an agent of these chats may be idle.
pub(crate) const IDLE_WINDOW: Duration = Duration::from_secs(5 * 60);

const GIB: u64 = 1 << 30;

/// How many agents may be open on a machine with `memory` bytes. A machine is
/// sold as 8 GB and says a little less, never more.
fn limit_for(memory: Option<u64>) -> usize {
    match memory {
        Some(bytes) if bytes <= 8 * GIB => 3,
        Some(bytes) if bytes > 16 * GIB => 8,
        Some(_) | None => 5,
    }
}

/// Whom an agent is open for. A member has at most one open chat per place.
type Key = (MemberId, Place);

/// The places that are taken, and by how many callers. The agent of such a
/// place is starting, or its turn is about to begin.
type Held = Arc<Mutex<HashMap<Key, usize>>>;

pub(super) struct OpenAgents {
    pub(super) limit: usize,
    /// Held while a caller counts, closes and takes a place, so two of them
    /// never take the same one. Not held while an agent starts.
    counting: tokio::sync::Mutex<()>,
    held: Held,
}

impl OpenAgents {
    /// With the limit of this machine.
    pub(super) fn here() -> Self {
        let memory = crate::machine_memory::total_bytes();
        let limit = limit_for(memory);
        log::info!(
            "[crew] up to {limit} agents may be open outside personal chats (memory: {})",
            memory.map_or_else(
                || "unknown".to_string(),
                |bytes| format!("{} MiB", bytes >> 20)
            )
        );
        Self {
            limit,
            counting: tokio::sync::Mutex::default(),
            held: Held::default(),
        }
    }
}

/// A place for one agent. Keep it until the turn it is for has begun: until
/// then the agent looks idle.
#[derive(Debug)]
pub(crate) struct Room {
    held: Held,
    key: Key,
}

impl Room {
    fn take(held: &Held, key: Key) -> Self {
        *held.lock().entry(key.clone()).or_default() += 1;
        Self {
            held: Arc::clone(held),
            key,
        }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let mut held = self.held.lock();
        if let Some(callers) = held.get_mut(&self.key) {
            *callers -= 1;
            if *callers == 0 {
                held.remove(&self.key);
            }
        }
    }
}

/// Every open agent is at work, so there is no place for another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoRoom;

/// An agent that has only chats that are not personal.
struct OpenAgent {
    id: AgentId,
    chats: Vec<String>,
    /// Whom its chats take turns for. None for one that only has ended chats,
    /// which still counts.
    keys: Vec<Key>,
}

impl CrewStore {
    /// A place for the agent of `member` in `place`, for which an idle one may
    /// be closed. `None` for the personal chat, which needs none.
    pub(super) async fn room(
        &self,
        acp: &AcpManager,
        member: &MemberId,
        place: &Place,
    ) -> Result<Option<Room>, NoRoom> {
        if place.is_personal() {
            return Ok(None);
        }
        let key = (member.clone(), place.clone());
        let agents = &self.open_agents;
        let _counting = agents.counting.lock().await;
        let open = self.agents_for_places(acp).await;
        let held: HashSet<Key> = agents.held.lock().keys().cloned().collect();
        let is_open = |key: &Key| open.iter().any(|agent| agent.keys.contains(key));
        if !held.contains(&key) && !is_open(&key) {
            let starting = held.iter().filter(|key| !is_open(key)).count();
            let over = (open.len() + starting + 1).saturating_sub(agents.limit);
            if !close_idle(acp, &open, &held, over).await {
                log::info!(
                    "[crew] {member} waits for a free place: {} agents are open or start",
                    open.len() + starting
                );
                return Err(NoRoom);
            }
        }
        Ok(Some(Room::take(&agents.held, key)))
    }

    /// [`Self::room`] for a chat that is about to reopen; `None` also for one
    /// that is no member's.
    async fn room_of_chat(&self, acp: &AcpManager, chat: &str) -> Result<Option<Room>, NoRoom> {
        match self.seat(chat) {
            Some(seat) => self.room(acp, &seat.member, &seat.place).await,
            None => Ok(None),
        }
    }

    async fn agents_for_places(&self, acp: &AcpManager) -> Vec<OpenAgent> {
        let mut open = Vec::new();
        for id in acp.list_agents() {
            // One that is gone by now is not open.
            let chats = acp.agent_session_ids(&id).await.unwrap_or_default();
            let Some(seats) = self.seats_in_places(&chats) else {
                continue;
            };
            let takes_turns = seats.into_iter().filter(|seat| seat.stand == Stand::Open);
            let keys = takes_turns.map(|seat| (seat.member, seat.place)).collect();
            open.push(OpenAgent { id, chats, keys });
        }
        open
    }

    /// What `chats`, those of one agent, are; `None` when there is none, or one
    /// that is personal or no member's.
    fn seats_in_places(&self, chats: &[String]) -> Option<Vec<Seat>> {
        let in_place = |chat: &String| self.seat(chat).filter(|seat| !seat.place.is_personal());
        let seats: Vec<Seat> = chats.iter().map(in_place).collect::<Option<_>>()?;
        (!seats.is_empty()).then_some(seats)
    }
}

/// Closes the `count` agents of `open` that are idle the longest. Answers
/// whether it could; when too few are idle it closes none.
async fn close_idle(
    acp: &AcpManager,
    open: &[OpenAgent],
    held: &HashSet<Key>,
    count: usize,
) -> bool {
    if count == 0 {
        return true;
    }
    let mut idle = Vec::new();
    for agent in open {
        let is_wanted = agent.keys.iter().any(|key| held.contains(key))
            || agent.chats.iter().any(|chat| wakes_soon(chat));
        if is_wanted {
            continue;
        }
        match acp.agent_activity(&agent.id).await {
            Ok(activity) if !activity.has_evidence() => {
                idle.push((activity.last_active_at, &agent.id));
            }
            _ => {}
        }
    }
    if idle.len() < count {
        return false;
    }
    idle.sort_by_key(|(last_active_at, _)| *last_active_at);
    let mut left = count;
    for (_, agent) in idle {
        // It is asked again right before the stop.
        if close_if_idle(acp, agent, Instant::now(), Duration::ZERO).await {
            log::info!("[crew] closed idle agent {agent} to make room for another");
            left -= 1;
        }
        if left == 0 {
            return true;
        }
    }
    false
}

/// Whether the host is about to tell `chat` what its sub-agents did.
fn wakes_soon(chat: &str) -> bool {
    crate::acp::orchestrator::installed().is_some_and(|engine| engine.wakes_soon(chat))
}

/// [`CrewStore::room`] for the agent that is about to reopen `chat` on this
/// host; `None` for a chat that needs none.
pub(crate) async fn room_to_reopen(acp: &AcpManager, chat: &str) -> Result<Option<Room>, NoRoom> {
    match super::installed() {
        Some(store) => store.room_of_chat(acp, chat).await,
        None => Ok(None),
    }
}

/// Whether `agent` has chats of crew members and none of them is personal.
pub(crate) async fn is_for_places(acp: &AcpManager, agent: &AgentId) -> bool {
    let Some(store) = super::installed() else {
        return false;
    };
    let chats = acp.agent_session_ids(agent).await.unwrap_or_default();
    store.seats_in_places(&chats).is_some()
}

#[cfg(test)]
#[path = "open_agents_tests.rs"]
mod open_agents_tests;
