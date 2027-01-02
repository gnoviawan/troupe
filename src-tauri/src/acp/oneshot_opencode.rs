//! OpenCode in a one-shot session. Its own modes run tools without asking, so
//! the run gets an agent of its own that has only the allowed tools
//! (`vendor::opencode`), or does not start.

use agent_client_protocol::v1::schema::{AgentCapabilities, McpServer, SessionModeState};

use super::OneShotError;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::session::ToolAllowlist;
use crate::acp::vendor::opencode::{self, safety};

/// Start the process with the limits of the run.
pub(super) fn plan(
    config: &mut AgentConfig,
    cwd: &str,
    tools: &ToolAllowlist,
    servers: &[McpServer],
) -> impl Sized {
    let limits = safety::Limits {
        tools: tools.clone(),
        cwd: cwd.to_string(),
        servers: crate::acp::manager::opencode_safety::server_names(servers),
    };
    safety::plan(config, safety::Plan::Headless(limits))
}

pub(super) fn refuse(agent: &AgentId, why: &str) -> OneShotError {
    log::warn!("[acp-opencode] agent {agent}: headless run refused: {why}");
    OneShotError::Spawn(format!(
        "Troupe cannot limit the tools of this OpenCode ({why}). Update OpenCode to 2.6 or later, or use another agent."
    ))
}

/// Whether the agent is an OpenCode that can hold the limits. An OpenCode
/// that cannot is refused before a session opens.
pub(super) fn check(
    agent: &AgentId,
    capabilities: &AgentCapabilities,
) -> Result<bool, OneShotError> {
    if !crate::acp::approval_reach::runs_opencode(&agent.0) {
        return Ok(false);
    }
    let live = opencode::live(&agent.0).filter(|_| opencode::adapted(capabilities));
    match live {
        Some(live) if safety::supported(&live.version()) => Ok(true),
        Some(live) => Err(refuse(agent, &format!("version {}", live.version()))),
        None => Err(refuse(agent, "unknown or old version")),
    }
}

/// The session must run in the limited agent.
pub(super) fn ensure(
    agent: &AgentId,
    session: &SessionId,
    modes: Option<&SessionModeState>,
) -> Result<(), OneShotError> {
    let elsewhere = modes.is_some_and(|m| m.current_mode_id.0.as_ref() != safety::RUN_MODE);
    if elsewhere || !safety::confined(&agent.0, &session.0) {
        return Err(refuse(agent, "the limited mode is not in effect"));
    }
    Ok(())
}
