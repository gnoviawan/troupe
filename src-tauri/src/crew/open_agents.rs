//! How many agents may be open for the chats that are not personal. Each such
//! chat has an agent of its own, so a member in five groups would hold five.
//! Past the limit the one that is idle the longest is closed before another
//! starts; its chat reopens with its session at the next turn. Nothing at work
//! is ever closed: when no agent is idle, the turn waits for a free place. At
//! work is also an agent that is about to get a prompt: one the host makes
//! ready, one after a move to another account, an edited draft, or the news
//! of its sub-agents.
//!
//! One at work whose turn does not go on now keeps its work and lends its
//! place ([`lends`]): it waits for the user's answer, left a server running, or
//! hangs. The limit is there because of what working agents take, and one that
//! nobody answers would hold up every group for a day. No more than
//! [`MOST_LENT`] places are lent at a time.
//!
//! How many of these agents may have a turn at once is a smaller number, and
//! what a turn waits for first ([`super::rooms::who_first`]).
//!
//! The personal chats do not count and are never closed for this. Nor does a
//! person wait: a chat a client opens on its own agent counts, and the host
//! makes up for it the next time.
//!
//! These agents are also closed after [`IDLE_WINDOW`] by the reaper
//! (`crate::web::agent_reaper`), which knows what idle is.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::model::MemberId;
use super::place::Place;
use super::seats::Stand;
use super::store::CrewStore;
use crate::acp::config::AgentId;
use crate::acp::{AcpManager, AgentActivity};
use crate::web::agent_reaper::close_if_idle;

/// How long an agent of these chats may be idle.
pub(crate) const IDLE_WINDOW: Duration = Duration::from_secs(5 * 60);

/// How long an agent may take to answer while the others are counted. One that
/// hangs must not hold up every group.
const ANSWER_LIMIT: Duration = Duration::from_secs(2);

/// After how long without a sign of life an agent in a turn hangs. As long as a
/// transcript waits for a turn.
const HANGS_AFTER: Duration = Duration::from_secs(2 * 60 * 60);

/// How many places are lent at a time: six that nobody answers stop no one, and
/// the memory of the machine still sets an end.
const MOST_LENT: usize = 6;

const GIB: u64 = 1 << 30;

/// How many agents may be open with `memory` bytes. A machine is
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

/// What [`CrewStore::close_idle`] could do about the room.
#[derive(Default)]
struct Made {
    closed: usize,
    /// Those at work that lend their place.
    lent: usize,
}

/// Whether an agent that is not idle lends its place. What ends by itself, a
/// turn or a sub-agent, keeps it.
fn lends(activity: &AgentActivity, now: Instant) -> bool {
    let asks =
        activity.pending_permissions + activity.pending_questions + activity.pending_elicitations;
    let works = activity.active_turns
        + activity.unprompted_sessions
        + activity.running_subagents
        + activity.running_orchestrated_runs
        + activity.reopens_in_flight;
    let silent_for = now.saturating_duration_since(activity.last_active_at);
    asks > 0 || works == 0 || silent_for >= HANGS_AFTER
}

/// The agents that are open for members' chats.
#[derive(Default)]
struct Open {
    /// Those that count.
    agents: Vec<OpenAgent>,
    /// Whom an agent has a chat for. A client may have opened such a chat on
    /// the agent of the personal one, which does not count.
    live: HashSet<Key>,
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
        let open = self.open_now(acp).await;
        let held: HashSet<Key> = agents.held.lock().keys().cloned().collect();
        if !held.contains(&key) && !open.live.contains(&key) {
            let starting = held.difference(&open.live).count();
            let taken = open.agents.len() + starting;
            let over = (taken + 1).saturating_sub(agents.limit);
            let made = self.close_idle(acp, &open.agents, &held, over).await;
            if over > made.closed + made.lent.min(MOST_LENT) {
                log::info!(
                    "[crew] {member} waits for a free place: {taken} agents are open or start"
                );
                return Err(NoRoom);
            }
        }
        Ok(Some(Room::take(&agents.held, key)))
    }

    /// [`Self::room`] for a chat that is about to reopen; `None` also for one
    /// that is no member's.
    pub(super) async fn room_of_chat(
        &self,
        acp: &AcpManager,
        chat: &str,
    ) -> Result<Option<Room>, NoRoom> {
        match self.seat(chat) {
            Some(seat) => self.room(acp, &seat.member, &seat.place).await,
            None => Ok(None),
        }
    }

    async fn open_now(&self, acp: &AcpManager) -> Open {
        let mut open = Open::default();
        for id in acp.list_agents() {
            // One that is gone by now is not open.
            let Some(chats) = in_time(acp.agent_session_ids(&id)).await else {
                continue;
            };
            let takes_turns = chats
                .iter()
                .filter_map(|chat| self.seat(chat))
                .filter(|seat| seat.stand == Stand::Open && !seat.place.is_personal());
            let keys: Vec<Key> = takes_turns.map(|seat| (seat.member, seat.place)).collect();
            open.live.extend(keys.iter().cloned());
            if self.are_all_in_places(&chats) {
                open.agents.push(OpenAgent { id, chats, keys });
            }
        }
        open
    }

    /// Whether an agent with `chats` has any, and each is a member's and not
    /// personal.
    fn are_all_in_places(&self, chats: &[String]) -> bool {
        let is_in_place = |chat: &String| {
            self.seat(chat)
                .is_some_and(|seat| !seat.place.is_personal())
        };
        !chats.is_empty() && chats.iter().all(is_in_place)
    }

    /// Closes up to `count` agents of `open`, first those that can open their
    /// chats again and of these the one that is idle the longest.
    async fn close_idle(
        &self,
        acp: &AcpManager,
        open: &[OpenAgent],
        held: &HashSet<Key>,
        count: usize,
    ) -> Made {
        let mut made = Made::default();
        if count == 0 {
            return made;
        }
        let gets_a_prompt = |chat: &String| {
            wakes_soon(chat) || acp.is_host_moving(chat) || self.requests.edit_goes_first(chat)
        };
        let mut idle = Vec::new();
        for agent in open {
            let is_wanted = agent.keys.iter().any(|key| held.contains(key))
                || agent.chats.iter().any(gets_a_prompt);
            if is_wanted {
                continue;
            }
            match in_time(acp.agent_activity(&agent.id)).await {
                Some(activity) if !activity.has_evidence() => {
                    let loses_its_chats = !acp.can_reopen_chats(&agent.id);
                    idle.push((loses_its_chats, activity.last_active_at, &agent.id));
                }
                Some(activity) if lends(&activity, Instant::now()) => made.lent += 1,
                _ => {}
            }
        }
        idle.sort_by_key(|(loses_its_chats, last_active_at, _)| {
            (*loses_its_chats, *last_active_at)
        });
        for (.., agent) in idle {
            if made.closed == count {
                break;
            }
            // It is asked again right before the stop.
            if close_if_idle(acp, agent, Instant::now(), Duration::ZERO).await {
                log::info!("[crew] closed idle agent {agent} to make room for another");
                made.closed += 1;
            }
        }
        made
    }
}

/// What an agent answers; `None` when it is gone or takes too long.
async fn in_time<T>(answer: impl Future<Output = Result<T, String>>) -> Option<T> {
    let answer = tokio::time::timeout(ANSWER_LIMIT, answer).await;
    answer.ok()?.ok()
}

/// Whether the host is about to tell `chat` what its sub-agents did.
fn wakes_soon(chat: &str) -> bool {
    crate::acp::orchestrator::installed().is_some_and(|engine| engine.wakes_soon(chat))
}

/// Whether a person's edited draft is about to go to `chat` on this host.
pub(crate) fn edit_goes_first(chat: &str) -> bool {
    super::installed().is_some_and(|store| store.requests.edit_goes_first(chat))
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
    store.are_all_in_places(&chats)
}

#[cfg(test)]
#[path = "open_agents_tests.rs"]
mod open_agents_tests;
