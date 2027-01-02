//! Shared pieces of the Claude, Codex and Antigravity limit supervisors: the
//! turn clock, the set of accounts that just reached a limit, the roomiest
//! account for a new chat, moving one chat onto a new agent, and the turn that
//! goes on there ([`notice`]). Each supervisor keeps its own schedule and its
//! own decision.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

use crate::acp::claude_limit::decide::{first_with_room, rank_alternatives, Candidate};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::{
    is_reopen_unsupported, is_unanswered, HostMove, LaunchRecipe, ACP_RESOURCE_NOT_FOUND_PREFIX,
};
use crate::acp::{AcpManager, LaunchChat, SpawnScope};
use crate::logging::redact_session_id;

mod notice;
pub(crate) use notice::{is_notice_turn, next_step, send_notice, NextStep, NotTaken};

/// Numbers the turns of every chat. A supervisor acts on one input at a
/// time, so a `TurnStarted` can wait in its inbox while it resumes another
/// chat; it reads the clock instead, which the driver sets before the agent
/// sees the prompt.
#[derive(Default)]
pub(crate) struct TurnClock {
    /// The last turn number, and the last turn of each chat whose
    /// `TurnStarted` the supervisor has not handled yet.
    turns: parking_lot::Mutex<(u64, HashMap<String, u64>)>,
}

impl TurnClock {
    pub(crate) fn start(&self, session_id: &str) -> u64 {
        let mut turns = self.turns.lock();
        turns.0 += 1;
        let seq = turns.0;
        turns.1.insert(session_id.to_string(), seq);
        seq
    }

    /// The last turn number of any chat.
    pub(crate) fn now(&self) -> u64 {
        self.turns.lock().0
    }

    /// A turn of the chat started after `mark` (a [`Self::now`] reading).
    pub(crate) fn started_since(&self, session_id: &str, mark: u64) -> bool {
        self.turns
            .lock()
            .1
            .get(session_id)
            .is_some_and(|seq| *seq > mark)
    }

    /// The supervisor handled turn `seq`. A later turn keeps its entry until
    /// its own `TurnStarted` is handled.
    pub(crate) fn settle(&self, session_id: &str, seq: u64) {
        let mut turns = self.turns.lock();
        if turns.1.get(session_id) == Some(&seq) {
            turns.1.remove(session_id);
        }
    }
}

/// Accounts that reached a limit, until their reset. The supervisor marks
/// them; a new chat's Account pick reads them. A cached usage read can still
/// show room for an Account that just reached its limit.
#[derive(Default)]
pub(crate) struct LimitedAccounts(parking_lot::Mutex<HashMap<String, SystemTime>>);

impl LimitedAccounts {
    pub(crate) fn mark(&self, account_id: &str, until: SystemTime) {
        self.0.lock().insert(account_id.to_string(), until);
    }

    pub(crate) fn snapshot(&self) -> HashMap<String, SystemTime> {
        self.0.lock().clone()
    }
}

/// The Account of `candidates` with the most room for a new chat: the
/// ranking a chat at its limit moves by, skipping the Accounts in
/// `limited_until` whose limit has not reset at `now`. `None` when none has
/// room.
#[must_use]
pub(crate) fn roomiest_account(
    candidates: &[Candidate],
    limited_until: &HashMap<String, SystemTime>,
    now: SystemTime,
) -> Option<String> {
    first_with_room(&rank_alternatives(candidates), limited_until, now).cloned()
}

/// The chats whose limit a supervisor was told of and still works on: it reads
/// the accounts, or moves the chat. A chat counts from the moment the limit is
/// noticed, so also while the supervisor is busy with another one.
#[derive(Default)]
pub(crate) struct Deciding(parking_lot::Mutex<HashMap<String, usize>>);

impl Deciding {
    /// The limit of `chat` waits for a decision until the answer is dropped,
    /// also when no supervisor ever takes it.
    pub(crate) fn begin(self: &Arc<Self>, chat: &str) -> Undecided {
        *self.0.lock().entry(chat.to_string()).or_default() += 1;
        Undecided {
            chats: Arc::clone(self),
            chat: chat.to_string(),
        }
    }

    pub(crate) fn is_on(&self, chat: &str) -> bool {
        self.0.lock().contains_key(chat)
    }
}

/// See [`Deciding::begin`].
pub(crate) struct Undecided {
    chats: Arc<Deciding>,
    chat: String,
}

impl Drop for Undecided {
    fn drop(&mut self) {
        let mut chats = self.chats.0.lock();
        if let Some(limits) = chats.get_mut(&self.chat) {
            *limits -= 1;
            if *limits == 0 {
                chats.remove(&self.chat);
            }
        }
    }
}

impl AcpManager {
    /// Whether a supervisor has yet to say what happens with `chat`, which
    /// reached the limit of its account.
    pub(crate) fn decides_on_limit(&self, chat: &str) -> bool {
        self.claude_limit().is_some_and(|it| it.is_deciding(chat))
            || self.codex_limit().is_some_and(|it| it.is_deciding(chat))
            || self
                .antigravity_limit()
                .is_some_and(|it| it.is_deciding(chat))
    }
}

pub(crate) enum Relaunch {
    /// The chat runs on this new agent.
    Done(AgentId),
    /// Another agent than the one being replaced holds the chat now: a
    /// client opened it there.
    HeldElsewhere(AgentId),
}

/// `error` with the chat's id shortened, for the log.
pub(crate) fn scrub(error: &str, session_id: &SessionId) -> String {
    if session_id.0.is_empty() {
        return error.to_string();
    }
    error.replace(&session_id.0, &redact_session_id(&session_id.0))
}

/// The live agent that holds the chat, other than `except`.
pub(crate) async fn live_owner(
    acp: &AcpManager,
    session_id: &SessionId,
    except: Option<&AgentId>,
) -> Option<AgentId> {
    for agent in acp.list_agents() {
        if Some(&agent) == except {
            continue;
        }
        if acp
            .owns_session(&agent, session_id.clone())
            .await
            .unwrap_or(false)
        {
            return Some(agent);
        }
    }
    None
}

/// Take the chat off `old_agent` and open it on a new agent started from its
/// recipe. `moving` holds the chat. `label` is the log prefix, such as
/// `claude-limit`. A new agent that cannot open the chat is stopped.
pub(crate) async fn relaunch(
    acp: &AcpManager,
    moving: &HostMove,
    session_id: &SessionId,
    old_agent: Option<&AgentId>,
    label: &str,
) -> Result<Relaunch, String> {
    let Some(mut recipe) = acp.launch_recipe(session_id) else {
        if old_agent.is_none() {
            return crate::acp::limit_recovery::reopen(acp, moving, session_id, label).await;
        }
        return Err("the host has no launch recipe for this chat".to_string());
    };
    // A crew chat moves into its member's home, or its parked folder once
    // the member was let go: the folder it launched in has moved away.
    let crew = crate::crew::reopen_home(&session_id.0, &recipe.cwd).await?;
    if let Some(crew) = &crew {
        recipe.cwd.clone_from(&crew.cwd);
    }
    if let Some(holder) = live_owner(acp, session_id, old_agent).await {
        return Ok(Relaunch::HeldElsewhere(holder));
    }
    if let Some(old) = old_agent {
        release(acp, old, session_id, label).await?;
    }
    let spawned = acp
        .spawn_with_command_id(
            recipe.launch.config.clone(),
            None,
            SpawnScope {
                project_id: recipe.launch.project_id.clone(),
                chat: LaunchChat::Existing(session_id.clone()),
            },
        )
        .await?;
    // `release` stops the old agent. The other supervisor may then forget the
    // stored recipe. Reopen from the copy taken before that stop, unless the
    // crew member the folder was worked out for was let go meanwhile.
    if let Some(Err(reason)) = crew.as_ref().map(crate::crew::CrewReopen::verify) {
        let _ = acp.kill(&spawned.agent_id).await;
        return Err(reason);
    }
    if let Err(failure) = reopen(acp, moving, &spawned.agent_id, session_id, &recipe, label).await {
        log::warn!(
            "[{label}] chat {} did not open on agent {}; stopping that agent",
            redact_session_id(&session_id.0),
            spawned.agent_id
        );
        if let Err(error) = acp.kill(&spawned.agent_id).await {
            log::warn!(
                "[{label}] stopping agent {} failed: {error}",
                spawned.agent_id
            );
        }
        return Err(failure.to_string());
    }
    Ok(Relaunch::Done(spawned.agent_id))
}

/// Cancel the chat's held turn on `old`, then stop `old` when no other
/// durable chat runs on it, or close only this chat there so the others
/// keep their agent and their turns.
pub(crate) async fn release(
    acp: &AcpManager,
    old: &AgentId,
    session_id: &SessionId,
    label: &str,
) -> Result<(), String> {
    if acp
        .is_turn_active(old, session_id.clone())
        .await
        .unwrap_or(false)
    {
        if let Err(error) = acp.cancel_prompt(old, session_id.clone()).await {
            log::warn!(
                "[{label}] cancelling the held turn failed: {}",
                scrub(&error, session_id)
            );
        }
    }
    let mut shared = false;
    for other in acp.agent_session_ids(old).await.unwrap_or_default() {
        let other = SessionId(other);
        if other != *session_id
            && !acp
                .is_ephemeral_session(old, other.clone())
                .await
                .unwrap_or(true)
        {
            shared = true;
            break;
        }
    }
    if !shared {
        if let Err(error) = acp.kill(old).await {
            log::warn!("[{label}] stopping agent {old} failed: {error}");
        }
        return Ok(());
    }
    log::info!(
        "[{label}] agent {old} keeps its other chats; closing only chat {} on it",
        redact_session_id(&session_id.0)
    );
    acp.close_session_keeping_recipe(old, session_id.clone())
        .await
        .map_err(|error| format!("the chat did not close on its old agent ({error})"))
}

/// Why a chat did not open on an agent: what each of the two calls answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReopenFailure {
    pub(crate) resume: String,
    pub(crate) load: String,
}

impl ReopenFailure {
    /// Whether no later try can open the session: the agent said that it does
    /// not have it, or it knows no call to open one. Any other answer, a
    /// sign-in or a timeout for example, says nothing about the session, so it
    /// may well be there at the next try.
    pub(crate) fn session_is_gone(&self) -> bool {
        [&self.resume, &self.load].into_iter().all(|error| {
            error.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX) || is_reopen_unsupported(error)
        })
    }

    /// Whether the agent refused without a reason that the host knows, so it may
    /// have lost the session. A call without an answer does not say that, nor
    /// does a reason with a tag of its own, a service at its limit for example.
    pub(crate) fn is_unexplained(&self) -> bool {
        [&self.resume, &self.load].into_iter().all(|error| {
            let has_other_reason =
                error.starts_with("ACP_") && !error.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX);
            !has_other_reason && !is_unanswered(error)
        })
    }
}

impl std::fmt::Display for ReopenFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "resume: {}; load: {}", self.resume, self.load)
    }
}

/// Resume `session_id` on `agent_id`, and load it when that fails.
pub(crate) async fn reopen(
    acp: &AcpManager,
    moving: &HostMove,
    agent_id: &AgentId,
    session_id: &SessionId,
    recipe: &LaunchRecipe,
    label: &str,
) -> Result<(), ReopenFailure> {
    // The chat's saved MCP selection wins over the list its last launch
    // used: the user may have changed it since (`set_chat_mcp_servers`). A
    // chat with no saved selection keeps the recipe's list.
    let mcp_servers = acp
        .mcp_servers_for_chat(&session_id.0, Some(agent_id))
        .await
        .or_else(|| recipe.mcp_servers.clone());
    let resumed = acp
        .resume_session_in_move(
            moving,
            agent_id,
            session_id.clone(),
            recipe.cwd.clone(),
            recipe.additional_directories.clone(),
            mcp_servers.clone(),
        )
        .await;
    let Err(resume) = resumed else {
        return Ok(());
    };
    if crate::acp::manager::is_final_refusal(&resume) {
        log::info!(
            "[{label}] resuming chat {} was refused for good ({}); not loading it",
            redact_session_id(&session_id.0),
            scrub(&resume, session_id)
        );
        return Err(ReopenFailure {
            load: resume.clone(),
            resume,
        });
    }
    log::info!(
        "[{label}] resuming chat {} failed ({}); loading it instead",
        redact_session_id(&session_id.0),
        scrub(&resume, session_id)
    );
    acp.load_session_in_move(
        moving,
        agent_id,
        session_id.clone(),
        recipe.cwd.clone(),
        recipe.additional_directories.clone(),
        mcp_servers,
    )
    .await
    .map(|_| ())
    .map_err(|load| ReopenFailure { resume, load })
}

#[cfg(test)]
#[path = "limit_runtime_tests.rs"]
mod tests;
