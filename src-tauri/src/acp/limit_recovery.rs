//! A scheduled limit resume whose launch recipe is gone: the host restarted
//! while the chat waited. The chat reopens from its saved session through
//! [`crate::acp::chat_turn`], as a host-authored message reopens one.

use std::time::Duration;

use crate::acp::config::SessionId;
use crate::acp::limit_runtime::{live_owner, Relaunch};
use crate::acp::manager::HostMove;
use crate::acp::AcpManager;
use crate::automation::agents::{AgentRegistry, FILE_NAME};
use crate::logging::redact_session_id;

/// The supervisors start before the project registry, the orchestrator and
/// the automation service that a reopen reads. A resume that came due while
/// the host was down waits this long for them.
const SERVICES_WAIT: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(20)
};

/// Whether a due resume of `session_id` can go on: the host has its launch
/// recipe, or can reopen it from its saved session on `config_id`.
pub(crate) async fn can_resume(acp: &AcpManager, session_id: &SessionId, config_id: &str) -> bool {
    if acp.launch_recipe(session_id).is_some() {
        return true;
    }
    let Some(metadata) = acp
        .persistence()
        .and_then(|persistence| persistence.metadata(&session_id.0).ok())
    else {
        return false;
    };
    let saved = metadata
        .stable_agent_namespace
        .as_deref()
        .and_then(|namespace| namespace.strip_prefix("config:"));
    if saved != Some(config_id) {
        log::warn!(
            "[limit-recovery] chat {} was saved with another agent",
            redact_session_id(&session_id.0)
        );
        return false;
    }
    let state = acp.claude_agent();
    let known = state
        .state_dir()
        .is_some_and(|dir| AgentRegistry::open(dir.join(FILE_NAME)).contains(config_id));
    if !known {
        log::warn!(
            "[limit-recovery] no launch config is saved for chat {}",
            redact_session_id(&session_id.0)
        );
        return false;
    }
    wait_for_services().await;
    true
}

async fn wait_for_services() {
    let deadline = tokio::time::Instant::now() + SERVICES_WAIT;
    while crate::automation::service::installed().is_none() {
        if tokio::time::Instant::now() >= deadline {
            if !SERVICES_WAIT.is_zero() {
                log::warn!("[limit-recovery] host services are not all up; reopening anyway");
            }
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Reopen `session_id` from its saved session. `moving` holds the chat.
pub(crate) async fn reopen(
    acp: &AcpManager,
    moving: &HostMove,
    session_id: &SessionId,
    label: &str,
) -> Result<Relaunch, String> {
    if let Some(holder) = live_owner(acp, session_id, None).await {
        return Ok(Relaunch::HeldElsewhere(holder));
    }
    log::info!(
        "[{label}] chat {} has no launch recipe since the host restarted; reopening its saved session",
        redact_session_id(&session_id.0)
    );
    crate::acp::chat_turn::owner_in_move(acp, session_id, moving)
        .await
        .map(Relaunch::Done)
        .map_err(|reason| {
            format!("This chat could not continue after the host restarted ({reason}). Send a message to continue.")
        })
}

#[cfg(test)]
#[path = "limit_recovery_tests.rs"]
mod tests;
