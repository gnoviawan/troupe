//! Fork a Claude, Codex or Pi chat into a new chat, at its end or before one of
//! its user messages. An OpenCode chat forks at its end only.
//!
//! A short-lived process of the chat's adapter does the work, so the agent
//! that holds the chat is left alone and a stopped chat forks too. It reads
//! the cursors from the stored history when they are needed: live cursors
//! are missing after a resume. The fork is saved closed, with a copy of
//! Troupe's own history, and opens like any saved chat.

mod adapter;
mod cursors;
mod history;
mod opencode;

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;

pub(crate) use adapter::ForkSupport;
pub use opencode::delete_stored_session;

use adapter::Adapter;
use cursors::{cursor_before, saved_turns, NoCursor, SavedTurn};

use crate::acp::manager::{AcpManager, ForkLaunch, NoForkLaunch};
use crate::acp::session_payload::ControlsFold;
use crate::acp::session_persistence::{
    now_millis, PersistedEventRecord, SessionKind, SessionMetadata, SessionPersistence,
    SessionPersistenceError, UNASSIGNED_PROJECT_ID,
};
use crate::acp::SessionId;
use crate::logging::redact_session_id;

const ONLY_CLAUDE: &str = "Only Claude, Codex, OpenCode and Pi chats can be forked.";
const NO_FORK: &str =
    "This version of Claude cannot fork chats. Update the Claude agent and try again.";
const NO_CURSOR: &str =
    "This version of Claude cannot fork a chat at an earlier message. Update the Claude agent and try again.";
const FIRST: &str = "There is nothing before the first message. Start a new chat to change it.";
const BUSY: &str = "Wait until this reply finishes.";

#[derive(Debug, Clone)]
pub struct ForkRequest {
    pub session_id: String,
    /// The id of the user message to fork before. `None` forks the whole chat.
    pub before_message_id: Option<String>,
    /// Stamped on the fork, so that a resend finds it.
    pub command_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForkError {
    NotFound(&'static str),
    /// This chat, agent or message cannot be forked.
    Refused(&'static str),
    /// Not now.
    Busy(&'static str),
    /// A manager error, with its usual prefixes.
    Agent(String),
    Failed(&'static str),
}

impl std::fmt::Display for ForkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(why) | Self::Refused(why) | Self::Busy(why) | Self::Failed(why) => {
                f.write_str(why)
            }
            Self::Agent(why) => f.write_str(why),
        }
    }
}

/// Chats being forked now. Each fork starts a process of its own.
static IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

struct Slot(String);

impl Slot {
    fn claim(session: &str) -> Option<Self> {
        IN_FLIGHT
            .lock()
            .insert(session.to_string())
            .then(|| Self(session.to_string()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        IN_FLIGHT.lock().remove(&self.0);
    }
}

fn store_failed(error: SessionPersistenceError) -> ForkError {
    if matches!(error, SessionPersistenceError::SessionNotFound) {
        return ForkError::NotFound("This chat is no longer in the chat history.");
    }
    log::warn!("[acp-fork] the chat history failed: {error}");
    ForkError::Failed("The chat history could not be read or saved.")
}

/// Fork a chat. `still_wanted` is asked right before the fork is saved.
pub async fn fork_session(
    acp: &AcpManager,
    persistence: &Arc<SessionPersistence>,
    request: ForkRequest,
    still_wanted: impl Fn() -> Result<(), ForkError>,
) -> Result<SessionMetadata, ForkError> {
    let chat = redact_session_id(&request.session_id);
    log::info!(
        "[acp-fork] start session_id={chat} at={}",
        if request.before_message_id.is_some() {
            "message"
        } else {
            "end"
        }
    );
    let result = match Slot::claim(&request.session_id) {
        Some(_slot) => run(acp, persistence, &request, still_wanted).await,
        None => Err(ForkError::Busy("This chat is already being forked.")),
    };
    match &result {
        Ok(fork) => log::info!(
            "[acp-fork] forked session_id={chat} into={} messages={}",
            redact_session_id(&fork.session_id),
            fork.message_count
        ),
        Err(error) => log::warn!(
            "[acp-fork] failed session_id={chat}: {}",
            crate::acp::manager::stderr_ring::redact_line(&error.to_string())
        ),
    }
    result
}

fn check_source(source: &SessionMetadata) -> Result<(), ForkError> {
    if source.discovered {
        return Err(ForkError::Refused("Import this chat before you fork it."));
    }
    // A quick chat without a folder of its own lives in a crew member's home.
    let crew = source.kind != SessionKind::Project && source.quick_chat_id.is_none();
    if crew
        || crate::crew::asking::ask_rules_of(&source.session_id)
            != crate::acp::manager::AskRules::None
    {
        return Err(ForkError::Refused("A crew member's chat cannot be forked."));
    }
    if source.kind == SessionKind::Project
        && source
            .project_id
            .as_deref()
            .is_none_or(|id| id.is_empty() || id == UNASSIGNED_PROJECT_ID)
    {
        return Err(ForkError::Refused(
            "A chat without a project cannot be forked.",
        ));
    }
    if !std::path::Path::new(&source.cwd).is_dir() {
        return Err(ForkError::Refused("This chat's folder no longer exists."));
    }
    Ok(())
}

/// The index in `turns` of the message to fork before.
fn target_of(turns: &[SavedTurn], message: &str) -> Result<usize, ForkError> {
    let at = turns
        .iter()
        .rposition(|turn| turn.id == message)
        .ok_or(ForkError::NotFound(
            "This message is not in the saved chat history.",
        ))?;
    if turns[at].steered {
        return Err(ForkError::Refused(
            "A message sent into a running reply cannot start a fork.",
        ));
    }
    if at == 0 {
        return Err(ForkError::Refused(FIRST));
    }
    Ok(at)
}

async fn ensure_idle(acp: &AcpManager, chat: &SessionId) -> Result<(), ForkError> {
    if acp.is_host_moving(&chat.0) {
        return Err(ForkError::Busy(
            "This chat is moving to another agent. Try again in a moment.",
        ));
    }
    if let Some(owner) = acp.fork_owner(chat).await {
        if acp.fork_source_busy(&owner, chat).await {
            return Err(ForkError::Busy(BUSY));
        }
    }
    Ok(())
}

fn prompts(records: &[PersistedEventRecord]) -> usize {
    records
        .iter()
        .filter(|record| matches!(record.type_.as_str(), "user_prompt" | "user_steer"))
        .count()
}

async fn run(
    acp: &AcpManager,
    persistence: &Arc<SessionPersistence>,
    request: &ForkRequest,
    still_wanted: impl Fn() -> Result<(), ForkError>,
) -> Result<SessionMetadata, ForkError> {
    let chat = SessionId(request.session_id.clone());
    let source = persistence.metadata(&chat.0).map_err(store_failed)?;
    check_source(&source)?;
    if !matches!(
        crate::crew::reopen_cwd(&chat.0, &source.cwd).await,
        Ok(None)
    ) {
        return Err(ForkError::Refused("A crew member's chat cannot be forked."));
    }
    let whole = request.before_message_id.is_none();
    if whole {
        ensure_idle(acp, &chat).await?;
    }
    let owner = acp.fork_owner(&chat).await;
    if let Some(owner) = &owner {
        // The model of a chat that is reopening is being put back.
        if acp.options_restored(owner, &chat).await.is_err() {
            return Err(ForkError::Busy(
                "This chat is still opening. Try again in a moment.",
            ));
        }
    }
    persistence
        .flush_session(&chat.0)
        .await
        .map_err(store_failed)?;
    let source = persistence.metadata(&chat.0).map_err(store_failed)?;
    let records = persistence
        .replay_after_async(chat.0.clone(), 0)
        .await
        .map_err(store_failed)?;
    if records.iter().any(|record| record.type_ == "agent_switch") {
        return Err(ForkError::Refused(
            "This chat went on with another agent. Fork it from its newest part.",
        ));
    }
    let turns = saved_turns(&records);
    if turns.is_empty() {
        return Err(ForkError::Refused("This chat has no messages to fork yet."));
    }
    let target = match &request.before_message_id {
        Some(message) => Some(target_of(&turns, message)?),
        None => None,
    };
    let refused = |no| match no {
        NoForkLaunch::Unknown => ForkError::Refused("Open this chat once, then fork it."),
        NoForkLaunch::NotClaude => ForkError::Refused(ONLY_CLAUDE),
        NoForkLaunch::Failed(error) => ForkError::Agent(error),
    };
    let codex = acp
        .codex_fork(&source, owner.as_ref())
        .await
        .map_err(refused)?;
    if let Some(codex) = codex {
        let controls = acp
            .controls_of(&chat)
            .await
            .ok()
            .flatten()
            .or_else(|| ControlsFold::of_records(&records).controls());
        let fork = codex
            .fork(&source, &records, request.before_message_id.as_deref())
            .await?;
        let saved = async {
            if whole {
                ensure_unchanged(acp, persistence, &chat, &records).await?;
            }
            still_wanted()?;
            let cut = target.map(|target| turns[target].seq);
            let log = history::forked_log(&records, cut, &fork, controls.as_ref(), now_millis());
            codex.keep_account(&source, &fork).map_err(|error| {
                log::warn!("[acp-fork] the fork's account was not saved: {error}");
                ForkError::Failed("The fork could not get this chat's Codex account.")
            })?;
            persistence
                .register_fork(&source, &fork, request.command_id.clone(), log)
                .await
                .map_err(store_failed)
        }
        .await;
        if saved.is_err() {
            codex.discard(&fork).await;
        }
        return saved;
    }
    let launch = acp
        .fork_launch(&source, owner.as_ref())
        .await
        .map_err(refused)?;
    let is_opencode = launch.is_opencode();
    let (no_fork, no_cursor) = if is_opencode {
        (opencode::NO_FORK, opencode::NO_CURSOR)
    } else {
        (NO_FORK, NO_CURSOR)
    };
    if owner.as_ref().is_some_and(|owner| acp.refuses_fork(owner)) {
        return Err(ForkError::Refused(no_fork));
    }
    // The session the agent knows the chat by.
    let stored = if is_opencode {
        use crate::acp::vendor::opencode::relink;
        if !whole {
            return Err(ForkError::Refused(no_cursor));
        }
        let link = relink::link_of(persistence, &chat.0);
        if link.as_ref().is_some_and(|link| link.summary.is_some()) {
            return Err(ForkError::Refused(
                "Send a message in this chat first, then fork it.",
            ));
        }
        link.map_or_else(|| chat.0.clone(), |link| link.session)
    } else {
        chat.0.clone()
    };
    let controls = acp
        .controls_of(&chat)
        .await
        .ok()
        .flatten()
        .or_else(|| ControlsFold::of_records(&records).controls());

    let mut adapter = Adapter::start(&launch).await?;
    let made = async {
        if !adapter.support.fork {
            return Err(ForkError::Refused(no_fork));
        }
        let cursor = match target {
            Some(target) => {
                if !adapter.support.at_message {
                    return Err(ForkError::Refused(no_cursor));
                }
                let replayed = adapter.read(&chat.0, &source.cwd).await?;
                Some(cursor_before(&turns, &replayed, target).map_err(|no| {
                    ForkError::Refused(match no {
                        NoCursor::First => FIRST,
                        NoCursor::Unknown => {
                            "Claude did not keep this message, so the chat cannot be forked there."
                        }
                    })
                })?)
            }
            None => None,
        };
        adapter.fork(&stored, &source.cwd, cursor.as_deref()).await
    }
    .await;
    let fork = match made {
        Ok(fork) => fork,
        Err(error) => {
            adapter.stop().await;
            return Err(error);
        }
    };

    let saved = async {
        if whole {
            ensure_unchanged(acp, persistence, &chat, &records).await?;
        }
        still_wanted()?;
        let cut = target.map(|target| turns[target].seq);
        let log = history::forked_log(&records, cut, &fork, controls.as_ref(), now_millis());
        keep_profile(acp, &launch, &chat.0, &fork)?;
        let saved = persistence
            .register_fork(&source, &fork, request.command_id.clone(), log)
            .await
            .map_err(store_failed);
        if saved.is_err() {
            acp.claude_agent().forget_chat_account(&fork);
        }
        saved
    }
    .await;
    if saved.is_err() {
        adapter.discard(&fork).await;
    }
    adapter.stop().await;
    saved
}

async fn ensure_unchanged(
    acp: &AcpManager,
    persistence: &Arc<SessionPersistence>,
    chat: &SessionId,
    records: &[PersistedEventRecord],
) -> Result<(), ForkError> {
    // A turn that began meanwhile may be in the agent's copy alone.
    ensure_idle(acp, chat).await?;
    persistence
        .flush_session(&chat.0)
        .await
        .map_err(store_failed)?;
    let last = records.last().map_or(0, |record| record.seq);
    let newer = persistence
        .replay_after_async(chat.0.clone(), last)
        .await
        .map_err(store_failed)?;
    if prompts(&newer) > 0 {
        return Err(ForkError::Busy(BUSY));
    }
    Ok(())
}

fn keep_profile(
    acp: &AcpManager,
    launch: &ForkLaunch,
    source: &str,
    fork: &str,
) -> Result<(), ForkError> {
    if launch.is_opencode() {
        return Ok(());
    }
    acp.claude_agent()
        .fork_chat_profile(
            launch.project_id.as_deref().unwrap_or_default(),
            source,
            fork,
            launch.profile.as_deref(),
        )
        .map_err(|error| {
            log::warn!("[acp-fork] the fork's profile was not saved: {error}");
            ForkError::Failed("The fork could not get this chat's Claude account.")
        })
}

#[cfg(test)]
mod real_adapter_tests;
#[cfg(test)]
pub(crate) mod tests;
