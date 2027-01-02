//! OpenCode safety in the driver.

use super::*;
use crate::acp::approval_reach;
use crate::acp::session::ToolAllowlist;
use crate::acp::vendor::opencode::safety::{self, Limits, Opening};
use crate::acp::vendor::opencode::OPEN_META;

pub(super) mod questions;

/// Forgets a running OpenCode with its connection.
pub(super) struct Known(String);

impl Drop for Known {
    fn drop(&mut self) {
        approval_reach::forget_agent(&self.0);
    }
}

/// Keep the launch config, so that the agent can be known once it answered.
pub(super) fn watch(state: &Mutex<DriverState>, config: &AgentConfig, agent: &AgentId) -> Known {
    state.lock().opencode_mut().safety.config = Some(config.clone());
    Known(agent.0.clone())
}

/// The agent answered `initialize` with `name`.
pub(super) fn note_agent(state: &Mutex<DriverState>, agent: &AgentId, name: Option<&str>) {
    let config = state.lock().opencode_mut().safety.config.take();
    if let Some(config) = config {
        approval_reach::learn_agent(&agent.0, &config, name);
    }
}

impl AcpManager {
    /// What to judge the modes of a running OpenCode by, whatever its id.
    pub(crate) fn opencode_kind(&self, agent: &AgentId) -> Option<&'static str> {
        if !approval_reach::runs_opencode(&agent.0) {
            return None;
        }
        Some(if safety::offers_ask(&agent.0) {
            "opencode"
        } else {
            approval_reach::OPENCODE_UNGUARDED
        })
    }

    /// The same for a chat in which a person is promised the question. An
    /// OpenCode that was not started for that answers with what its user
    /// always allowed, so none of its modes counts as asking.
    pub(crate) fn opencode_kind_that_asks(&self, agent: &AgentId) -> Option<&'static str> {
        let kind = self.opencode_kind(agent)?;
        Some(if safety::strict(&agent.0) {
            kind
        } else {
            approval_reach::OPENCODE_UNGUARDED
        })
    }
}

fn marked(
    state: &Mutex<DriverState>,
    meta: Option<Meta>,
    opening: impl FnOnce() -> Opening,
) -> Option<Meta> {
    if !state.lock().opencode().on() {
        return meta;
    }
    let mut meta = meta.unwrap_or_default();
    meta.insert(OPEN_META.to_string(), opening().wire());
    Some(meta)
}

pub(crate) fn server_names(servers: &[McpServer]) -> Vec<String> {
    servers
        .iter()
        .filter_map(|server| match server {
            McpServer::Http(s) => Some(s.name.clone()),
            McpServer::Sse(s) => Some(s.name.clone()),
            McpServer::Stdio(s) => Some(s.name.clone()),
            _ => None,
        })
        .collect()
}

/// Whether the host gave the session its own tools. Only a session that is or
/// may become a chat gets them.
fn has_host_tools(servers: &[McpServer]) -> bool {
    matches!(servers.first(), Some(McpServer::Stdio(s))
        if s.name == "troupe" && s.args.iter().any(|a| a == crate::acp::host_mcp::CHILD_ARG))
}

/// `meta` for a `session/new`, with what the adapter must know.
#[allow(clippy::too_many_arguments)]
pub(super) fn opening(
    state: &Mutex<DriverState>,
    meta: Option<Meta>,
    profile: &AgentRuntimeProfile,
    cwd: &str,
    servers: &[McpServer],
    ephemeral: bool,
    child: Option<&ChildOrigin>,
    rules: AskRules,
    tools: Option<&ToolAllowlist>,
) -> Option<Meta> {
    marked(state, meta, || Opening {
        helper: ephemeral && child.is_none() && !profile.headless && !has_host_tools(servers),
        crew: child.is_none() && rules != AskRules::None,
        asks: child.is_some_and(asks),
        limits: profile.headless.then(|| Limits {
            tools: tools.cloned().unwrap_or_default(),
            cwd: cwd.to_string(),
            servers: server_names(servers),
        }),
    })
}

fn asks(child: &ChildOrigin) -> bool {
    !child.auto_approve || child.work.asking().is_some()
}

/// `meta` for a `session/load` or `session/resume`.
pub(super) fn reopening(
    state: &Mutex<DriverState>,
    meta: Option<Meta>,
    child: Option<&ChildOrigin>,
    rules: AskRules,
) -> Option<Meta> {
    marked(state, meta, || Opening {
        crew: child.is_none() && rules != AskRules::None,
        asks: child.is_some_and(asks),
        ..Opening::default()
    })
}

#[cfg(test)]
#[path = "opencode_safety_tests.rs"]
pub(crate) mod tests;
