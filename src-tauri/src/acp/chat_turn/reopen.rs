//! Recover a stopped chat for host-authored messages through the same
//! manager resume/load path used by clients and account recovery.

use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::LaunchRecipe;
use crate::acp::session_persistence::SessionPersistenceError;
use crate::acp::{AcpManager, LaunchChat, SpawnScope};
use crate::automation::agents::{AgentRegistry, FILE_NAME};
use crate::logging::redact_session_id;

/// Serialize recovery with every client reopen and account move. Recheck
/// ownership after taking the gate: another sender may have reopened it.
/// No credentials or launch recipes are persisted by this path.
pub(crate) async fn owner_for_send(acp: &AcpManager, chat: &SessionId) -> Result<AgentId, String> {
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

async fn recover(
    acp: &AcpManager,
    chat: &SessionId,
    moving: &crate::acp::manager::HostMove,
) -> Result<AgentId, String> {
    let persistence = acp.persistence().ok_or("chat persistence is unavailable")?;
    let metadata = persistence.metadata(&chat.0).map_err(|e| e.to_string())?;
    // A finalized healthy chat has no writer. A failed writer must keep
    // refusing: reopening it would otherwise clear its unhealthy latch.
    match persistence.ensure_writer_healthy(&chat.0) {
        Ok(()) | Err(SessionPersistenceError::SessionNotFound) => {}
        Err(error) => return Err(error.to_string()),
    }
    if let Some(owner) = super::live_owner(acp, chat).await {
        return Ok(owner);
    }
    let saved_mode = persistence.current_mode_id(&chat.0).await;
    let previous = acp.launch_recipe(chat);
    let config = match &previous {
        Some(recipe) => recipe.launch.config.clone(),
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
                .resolve(key)
                .ok_or_else(|| format!("the saved agent configuration {key} is unavailable"))?
        }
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
        .await?;
    let agent = spawned.agent_id;
    let reopened = async {
        let recipe = match previous {
            Some(recipe) => recipe,
            None => LaunchRecipe {
                agent_id: agent.clone(),
                launch: acp
                    .agent_launch(&agent)
                    .ok_or("the reopened agent stopped")?,
                cwd: metadata
                    .worktree_path
                    .clone()
                    .unwrap_or(metadata.cwd.clone()),
                additional_directories: Vec::new(),
                mcp_servers: Some(Vec::new()),
            },
        };
        crate::acp::limit_runtime::reopen(acp, moving, &agent, chat, &recipe, "chat-send").await?;
        if let Some(model) = metadata.model_id {
            acp.set_model(&agent, chat.clone(), model).await?;
        }
        if let Some(mode) = saved_mode {
            acp.set_mode(&agent, chat.clone(), mode).await?;
        }
        Ok::<(), String>(())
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
