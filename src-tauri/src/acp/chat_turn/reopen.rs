//! Recover a stopped chat for host-authored messages through the same
//! manager resume/load path used by clients and account recovery.
//!
//! Every refusal returned from here is caller-safe: agent stderr (where login
//! URLs and runtime diagnostics appear) goes only to the host log, masked.

use std::sync::Arc;

use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::stderr_ring::redact_line;
use crate::acp::manager::{
    classify_spawn_error, is_launch_refusal, HostMove, LaunchRecipe, SpawnFailure,
    ACP_AUTH_REQUIRED_PREFIX,
};
use crate::acp::session_persistence::{
    SessionMetadata, SessionPersistence, SessionPersistenceError, WriterClaim,
};
use crate::acp::{AcpManager, LaunchChat, SpawnScope};
use crate::automation::agents::{AgentRegistry, FILE_NAME};
use crate::logging::redact_session_id;

const NOT_RESTORED: &str = "the agent could not restore the saved session";

/// The step of a reopen that failed, for the caller-safe reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReopenStep {
    /// Starting the agent process.
    Spawn,
    /// `session/resume` and `session/load`.
    Restore,
    /// Putting back the saved model or mode.
    Settings,
}

/// What a tool caller may read about a failed reopen. `detail` is the raw
/// error and stays in the host log.
#[must_use]
pub(crate) fn caller_safe_reason(detail: &str, step: ReopenStep) -> &'static str {
    let lower = detail.to_ascii_lowercase();
    // A failed restore names both of its calls before what they answered.
    if detail.contains(ACP_AUTH_REQUIRED_PREFIX)
        || [
            "authentication",
            "unauthorized",
            "not logged in",
            "sign in",
            "log in",
        ]
        .iter()
        .any(|needle| lower.contains(*needle))
    {
        return "authentication required";
    }
    match classify_spawn_error(detail) {
        Some((SpawnFailure::AgentUnavailable, _)) => return "agent not installed",
        Some((SpawnFailure::InvalidAgentConfig, _)) => {
            return "the saved agent configuration is invalid"
        }
        None => {}
    }
    // Only the error itself: an attached agent stderr tail may mention a
    // missing file for an unrelated reason.
    let head = detail.split("\nagent stderr:\n").next().unwrap_or(detail);
    if is_launch_refusal(head) {
        return "agent not installed";
    }
    match step {
        ReopenStep::Spawn => "agent failed to start",
        ReopenStep::Restore => NOT_RESTORED,
        ReopenStep::Settings => "the saved model or mode could not be restored",
    }
}

/// Why a stopped chat got no agent. Its text is safe to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecoverError {
    /// The agent does not have the chat's session, or cannot open one again.
    SessionGone,
    /// It waits: as many agents are open as may be ([`crate::crew::room_to_reopen`]).
    NoRoom,
    /// The agent runs and did not open the session. It may at the next try, or
    /// it has lost the session and does not say so in words the host knows.
    NotRestored,
    /// Any other reason, a sign-in, an agent that ended or a full disk for
    /// example. It says nothing about the session.
    Failed(String),
}

impl std::fmt::Display for RecoverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionGone | Self::NotRestored => f.write_str(NOT_RESTORED),
            Self::NoRoom => {
                f.write_str("too many agents are open; the chat waits for a free place")
            }
            Self::Failed(reason) => f.write_str(reason),
        }
    }
}

impl From<String> for RecoverError {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

impl From<&str> for RecoverError {
    fn from(reason: &str) -> Self {
        Self::Failed(reason.to_string())
    }
}

/// The live agent that holds `chat`, reopening it from its saved session when
/// it stopped. A live owner with a healthy writer is returned without taking
/// the chat's host-move gate, so client agent listings are not held up.
pub(crate) async fn owner_for_send(
    acp: &AcpManager,
    chat: &SessionId,
) -> Result<AgentId, RecoverError> {
    if let Some(owner) = super::live_owner(acp, chat).await {
        // A host without persistence has no writer to check.
        let healthy = acp
            .persistence()
            .is_none_or(|persistence| persistence.ensure_writer_healthy(&chat.0).is_ok());
        if healthy {
            return Ok(owner);
        }
    }
    // Only what opens such a chat itself needs to know where it goes, and a busy
    // group reopens them all the time.
    let moving = if crate::crew::is_place_chat(&chat.0) {
        acp.begin_unlisted_move(chat).await
    } else {
        acp.begin_host_move(chat).await
    };
    owner_in_move(acp, chat, &moving).await
}

/// [`owner_for_send`] for a caller that already holds the chat's host move.
pub(crate) async fn owner_in_move(
    acp: &AcpManager,
    chat: &SessionId,
    moving: &HostMove,
) -> Result<AgentId, RecoverError> {
    let result = recover(acp, chat, moving).await;
    if let Err(reason) = &result {
        log::warn!(
            "[chat-send] chat {} recovery refused: {}",
            redact_session_id(&chat.0),
            crate::acp::limit_runtime::scrub(&reason.to_string(), chat)
        );
    }
    result
}

/// Log the raw failure (masked) and return the caller-safe reason.
fn refuse(chat: &SessionId, step: ReopenStep, detail: &str) -> &'static str {
    log::warn!(
        "[chat-send] chat {} reopen failed at {step:?}: {}",
        redact_session_id(&chat.0),
        redact_line(&crate::acp::limit_runtime::scrub(detail, chat))
    );
    caller_safe_reason(detail, step)
}

/// Log a persistence failure and return the caller-safe reason.
fn persistence_refusal(chat: &SessionId, error: &SessionPersistenceError) -> String {
    log::warn!(
        "[chat-send] chat {} history is not writable: {}",
        redact_session_id(&chat.0),
        crate::acp::limit_runtime::scrub(&error.to_string(), chat)
    );
    let reason = match error {
        SessionPersistenceError::SessionNotFound => "the chat's saved session is gone",
        _ => "the chat's history cannot be saved",
    };
    reason.to_string()
}

/// A writer that failed (still installed, or finalized while failing) is
/// never used as it is: it is replaced by one that must pass the durability
/// probe, for `owner` when an agent already holds the chat. A disk that still
/// cannot persist refuses here, before any agent starts; one that recovered
/// clears the failure. Returns whether a writer was installed.
async fn heal_writer(
    persistence: &SessionPersistence,
    chat: &SessionId,
    owner: Option<&AgentId>,
) -> Result<bool, String> {
    match persistence.ensure_writer_healthy(&chat.0) {
        Err(SessionPersistenceError::PersistenceUnhealthy(_)) => {}
        _ => return Ok(false),
    }
    log::info!(
        "[chat-send] chat {} writer failed earlier; probing a new one",
        redact_session_id(&chat.0)
    );
    persistence
        .reopen_writer_for(&chat.0, owner.map(|owner| owner.0.as_str()))
        .await
        .map(|_| true)
        .map_err(|error| persistence_refusal(chat, &error))
}

async fn recover(
    acp: &AcpManager,
    chat: &SessionId,
    moving: &HostMove,
) -> Result<AgentId, RecoverError> {
    let persistence = acp.persistence();
    if let Some(owner) = super::live_owner(acp, chat).await {
        if let Some(persistence) = &persistence {
            heal_writer(persistence, chat, Some(&owner)).await?;
        }
        return Ok(owner);
    }
    let persistence = persistence.ok_or("chat persistence is unavailable")?;
    let metadata = persistence
        .metadata(&chat.0)
        .map_err(|error| persistence_refusal(chat, &error))?;
    let healed = heal_writer(&persistence, chat, None).await?;
    let result = reopen_on_new_agent(acp, &persistence, chat, moving, metadata).await;
    if result.is_err() && healed {
        // The probed writer this recovery installed has no agent now.
        persistence
            .release_claim(&chat.0, None, WriterClaim::Installed)
            .await;
    }
    result
}

async fn reopen_on_new_agent(
    acp: &AcpManager,
    persistence: &Arc<SessionPersistence>,
    chat: &SessionId,
    moving: &HostMove,
    mut metadata: SessionMetadata,
) -> Result<AgentId, RecoverError> {
    // A crew chat reopens where the crew says (its member's home, or a
    // let-go member's parked folder), never where it was first recorded.
    // The answer stays bound to the member it was worked out for, and is
    // checked again right before the chat is restored in that folder.
    let crew = crate::crew::reopen_home(&chat.0, &metadata.cwd)
        .await
        .inspect_err(|_| {
            log::warn!(
                "[chat-send] chat {} has no crew home to reopen in",
                redact_session_id(&chat.0)
            );
        })?;
    let crew_cwd = crew.as_ref().map(|crew| crew.cwd.clone());
    if let Some(cwd) = &crew_cwd {
        metadata.cwd.clone_from(cwd);
    }
    // The saved controls, read before the reopen: resume/load records the
    // model the agent reports, which a failed restore must not leave behind.
    let saved_model = (metadata.model_id.clone(), metadata.model_name.clone());
    let saved_mode = persistence.current_mode_id(&chat.0).await;
    let previous = acp.launch_recipe(chat);
    let config = match &previous {
        Some(recipe) => crate::acp::opencode_launch::follow_host_saved(recipe.launch.config.clone()),
        None => {
            let key = metadata
                .stable_agent_namespace
                .as_deref()
                .and_then(|namespace| namespace.strip_prefix("config:"))
                .ok_or("the saved chat has no agent configuration identity")?;
            let state = acp.claude_agent();
            let dir = state
                .state_dir()
                .ok_or("the host agent registry is unavailable")?;
            AgentRegistry::open(dir.join(FILE_NAME))
                .resolve_for(key, metadata.project_id.as_deref())
                .ok_or_else(|| format!("the saved agent configuration {key} is unavailable"))?
        }
    };
    // Kept until the agent has the chat and counts by itself.
    let _room = crate::crew::room_to_reopen(acp, &chat.0)
        .await
        .map_err(|_| RecoverError::NoRoom)?;
    log::info!(
        "[chat-send] reopening stopped chat {}",
        redact_session_id(&chat.0)
    );
    let spawned = acp
        .spawn_with_command_id(
            config,
            None,
            SpawnScope {
                project_id: metadata.project_id.clone(),
                chat: LaunchChat::Existing(chat.clone()),
            },
        )
        .await
        .map_err(|detail| refuse(chat, ReopenStep::Spawn, &detail))?;
    let agent = spawned.agent_id;
    let reopened = async {
        let recipe = match previous {
            Some(mut recipe) => {
                if let Some(cwd) = &crew_cwd {
                    recipe.cwd.clone_from(cwd);
                }
                recipe
            }
            None => LaunchRecipe {
                agent_id: agent.clone(),
                launch: acp
                    .agent_launch(&agent)
                    .ok_or_else(|| refuse(chat, ReopenStep::Spawn, "the reopened agent stopped"))?,
                cwd: metadata
                    .worktree_path
                    .clone()
                    .unwrap_or(metadata.cwd.clone()),
                additional_directories: Vec::new(),
                // The list of a chat with no saved MCP selection (`reopen`
                // launches a saved one instead); `Some` so the session still
                // gets the host's own server.
                mcp_servers: Some(Vec::new()),
            },
        };
        if let Some(crew) = &crew {
            // About the member, not the session.
            crew.verify()
                .map_err(|detail| refuse(chat, ReopenStep::Restore, &detail))?;
        }
        let mending = crate::acp::manager::mend_gone_choices(&agent, chat);
        crate::acp::limit_runtime::reopen(acp, moving, &agent, chat, &recipe, "chat-send")
            .await
            .map_err(|failure| {
                let reason = refuse(chat, ReopenStep::Restore, &failure.to_string());
                if failure.session_is_gone() {
                    RecoverError::SessionGone
                } else if reason == NOT_RESTORED && failure.is_unexplained() {
                    RecoverError::NotRestored
                } else {
                    reason.into()
                }
            })?;
        drop(mending);
        let settings = async {
            use crate::acp::manager::skip_gone_choice;
            if let Some(model) = saved_model.0.clone() {
                let set = acp.set_model(&agent, chat.clone(), model.clone()).await;
                skip_gone_choice(&agent, chat, &model, set)?;
            }
            if let Some(mode) = saved_mode.clone() {
                let set = acp.set_mode(&agent, chat.clone(), mode.clone()).await;
                skip_gone_choice(&agent, chat, &mode, set)?;
            }
            Ok::<(), String>(())
        };
        if let Err(detail) = settings.await {
            persistence
                .restore_session_model(&chat.0, saved_model.0.clone(), saved_model.1.clone())
                .await;
            return Err(refuse(chat, ReopenStep::Settings, &detail).into());
        }
        writer_ready(persistence, chat, &agent)
            .await
            .map_err(RecoverError::from)
    }
    .await;
    if let Err(reason) = reopened {
        let _ = acp.kill(&agent).await;
        return Err(reason);
    }
    log::info!(
        "[chat-send] stopped chat {} is ready",
        redact_session_id(&chat.0)
    );
    Ok(agent)
}

/// The recovered agent must own a healthy durable writer before it takes a
/// turn. Resume/load claim the writer for `agent`, so a late teardown of the
/// stopped agent leaves it in place. A writer still missing (its reinstall
/// failed and the resume continued) or failed is reinstalled once more,
/// behind the probe.
async fn writer_ready(
    persistence: &SessionPersistence,
    chat: &SessionId,
    agent: &AgentId,
) -> Result<(), String> {
    if persistence.ensure_writer_healthy(&chat.0).is_ok() {
        return Ok(());
    }
    log::info!(
        "[chat-send] chat {} has no healthy writer after reopen; reinstalling it",
        redact_session_id(&chat.0)
    );
    persistence
        .reopen_writer_for(&chat.0, Some(agent.0.as_str()))
        .await
        .and_then(|_| persistence.ensure_writer_healthy(&chat.0))
        .map_err(|error| persistence_refusal(chat, &error))
}

#[cfg(test)]
#[path = "reopen_tests.rs"]
mod tests;
