//! Recover a stopped chat for host-authored messages through the same
//! manager resume/load path used by clients and account recovery.
//!
//! Every refusal returned from here is caller-safe: agent stderr (where login
//! URLs and runtime diagnostics appear) goes only to the host log, masked.

use std::sync::Arc;

use crate::acp::config::{AgentConfig, AgentId, SessionId};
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
    if detail.starts_with(ACP_AUTH_REQUIRED_PREFIX)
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
        ReopenStep::Restore => "the agent could not restore the saved session",
        ReopenStep::Settings => "the saved model or mode could not be restored",
    }
}

/// The live agent that holds `chat`, reopening it from its saved session when
/// it stopped. A live owner with a healthy writer is returned without taking
/// the chat's host-move gate, so client agent listings are not held up.
pub(crate) async fn owner_for_send(acp: &AcpManager, chat: &SessionId) -> Result<AgentId, String> {
    if let Some(owner) = super::live_owner(acp, chat).await {
        // A host without persistence has no writer to check.
        let healthy = acp
            .persistence()
            .is_none_or(|persistence| persistence.ensure_writer_healthy(&chat.0).is_ok());
        if healthy {
            return Ok(owner);
        }
    }
    let moving = acp.begin_host_move(chat).await;
    let result = recover(acp, chat, &moving).await;
    if let Err(reason) = &result {
        log::warn!(
            "[chat-send] chat {} recovery refused: {}",
            redact_session_id(&chat.0),
            crate::acp::limit_runtime::scrub(reason, chat)
        );
    }
    result
}

/// Log the raw failure (masked) and return the caller-safe reason.
fn refuse(chat: &SessionId, step: ReopenStep, detail: &str) -> String {
    let reason = caller_safe_reason(detail, step);
    log::warn!(
        "[chat-send] chat {} reopen failed at {step:?}: {}",
        redact_session_id(&chat.0),
        redact_line(&crate::acp::limit_runtime::scrub(detail, chat))
    );
    reason.to_string()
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

/// The launch of a stopped chat, rebuilt from its saved metadata.
pub(crate) struct SavedLaunch {
    config: AgentConfig,
    project_id: Option<String>,
}

/// Rebuild the launch of `chat` from its saved metadata and the host's agent
/// registry. `fallback` finds a config when the registry has none. Refused
/// when the chat ran another agent than `config_id`.
pub(crate) async fn saved_launch(
    acp: &AcpManager,
    chat: &SessionId,
    config_id: &str,
    project_id: Option<String>,
    fallback: impl std::future::Future<Output = Result<AgentConfig, String>>,
) -> Result<SavedLaunch, String> {
    let persistence = acp.persistence().ok_or("chat persistence is unavailable")?;
    let metadata = persistence
        .metadata(&chat.0)
        .map_err(|error| persistence_refusal(chat, &error))?;
    if saved_key(&metadata)? != config_id {
        return Err("the saved chat runs another agent".to_string());
    }
    let config = match saved_config(acp, &metadata) {
        Ok(config) => config,
        Err(reason) => fallback.await.map_err(|missing| {
            log::info!("[chat-send] chat {}: {missing}", redact_session_id(&chat.0));
            reason
        })?,
    };
    Ok(SavedLaunch {
        config,
        project_id: metadata.project_id.or(project_id),
    })
}

/// Open the stopped `chat` from `launch` while `moving` holds it. `None`
/// when an agent holds the chat already.
pub(crate) async fn reopen_saved(
    acp: &AcpManager,
    chat: &SessionId,
    moving: &HostMove,
    launch: SavedLaunch,
) -> Result<Option<AgentId>, String> {
    if super::live_owner(acp, chat).await.is_some() {
        return Ok(None);
    }
    recover_with(acp, chat, moving, Some(launch))
        .await
        .map(Some)
}

fn saved_key(metadata: &SessionMetadata) -> Result<&str, String> {
    metadata
        .stable_agent_namespace
        .as_deref()
        .and_then(|namespace| namespace.strip_prefix("config:"))
        .ok_or_else(|| "the saved chat has no agent configuration identity".to_string())
}

fn saved_config(acp: &AcpManager, metadata: &SessionMetadata) -> Result<AgentConfig, String> {
    let key = saved_key(metadata)?;
    let state = acp.claude_agent();
    let dir = state
        .state_dir()
        .ok_or("the host agent registry is unavailable")?;
    AgentRegistry::open(dir.join(FILE_NAME))
        .resolve(key)
        .ok_or_else(|| format!("the saved agent configuration {key} is unavailable"))
}

async fn recover(acp: &AcpManager, chat: &SessionId, moving: &HostMove) -> Result<AgentId, String> {
    recover_with(acp, chat, moving, None).await
}

async fn recover_with(
    acp: &AcpManager,
    chat: &SessionId,
    moving: &HostMove,
    saved: Option<SavedLaunch>,
) -> Result<AgentId, String> {
    let persistence = acp.persistence();
    if let Some(owner) = super::live_owner(acp, chat).await {
        if let Some(persistence) = &persistence {
            heal_writer(persistence, chat, Some(&owner)).await?;
        }
        return Ok(owner);
    }
    let persistence = persistence.ok_or("chat persistence is unavailable")?;
    let mut metadata = persistence
        .metadata(&chat.0)
        .map_err(|error| persistence_refusal(chat, &error))?;
    let config = saved.map(|saved| {
        metadata.project_id = saved.project_id;
        saved.config
    });
    let healed = heal_writer(&persistence, chat, None).await?;
    let result = reopen_on_new_agent(acp, &persistence, chat, moving, metadata, config).await;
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
    saved: Option<AgentConfig>,
) -> Result<AgentId, String> {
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
    let config = match (&previous, saved) {
        (Some(recipe), _) => recipe.launch.config.clone(),
        (None, Some(config)) => config,
        (None, None) => saved_config(acp, &metadata)?,
    };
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
            crew.verify()
                .map_err(|detail| refuse(chat, ReopenStep::Restore, &detail))?;
        }
        crate::acp::limit_runtime::reopen(acp, moving, &agent, chat, &recipe, "chat-send")
            .await
            .map_err(|detail| refuse(chat, ReopenStep::Restore, &detail))?;
        let settings = async {
            if let Some(model) = saved_model.0.clone() {
                acp.set_model(&agent, chat.clone(), model).await?;
            }
            if let Some(mode) = saved_mode.clone() {
                acp.set_mode(&agent, chat.clone(), mode).await?;
            }
            Ok::<(), String>(())
        };
        if let Err(detail) = settings.await {
            persistence
                .restore_session_model(&chat.0, saved_model.0.clone(), saved_model.1.clone())
                .await;
            return Err(refuse(chat, ReopenStep::Settings, &detail));
        }
        writer_ready(persistence, chat, &agent).await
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
