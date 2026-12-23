//! The host's own tools a member may run without the user's word: each checks
//! the member itself, and what it starts is judged again when it acts. Only
//! what an agent's adapter reports names a tool here, never a title, which
//! may hold the model's own words.

use agent_client_protocol::schema::v1::Meta;
use serde_json::Value;

use super::approvals::exposed_name;
use crate::automation::mcp::McpServerEntry;

/// The name every agent gets the host's own MCP server under.
const HOST_SERVER: &str = "troupe";
const ALLOWED: [&str; 2] = ["crew_hand_off", "crew_routine_propose"];

/// The MCP server and tool of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpCall {
    server: String,
    tool: String,
}

impl McpCall {
    /// From a tool name `mcp__<server>__<tool>`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
        Self::new(server, tool)
    }

    /// From a call its adapter marks as an MCP one (`is_mcp_tool_call`), whose
    /// input is `{server, tool, arguments}`.
    #[must_use]
    pub fn from_marked(meta: Option<&Meta>, input: Option<&Value>) -> Option<Self> {
        if meta?.get("is_mcp_tool_call")?.as_bool() != Some(true) {
            return None;
        }
        let part = |key: &str| input?.get(key)?.as_str();
        Self::new(part("server")?, part("tool")?)
    }

    fn new(server: &str, tool: &str) -> Option<Self> {
        (!server.is_empty() && !tool.is_empty()).then(|| Self {
            server: server.to_string(),
            tool: tool.to_string(),
        })
    }

    /// Whether this is one of the host's tools that never ask. Not while the
    /// user has a server agents see under the host's name.
    #[must_use]
    pub(super) fn never_asks(&self, registry: &[McpServerEntry]) -> bool {
        self.server == HOST_SERVER
            && ALLOWED.contains(&self.tool.as_str())
            && !registry
                .iter()
                .any(|server| exposed_name(&server.name) == HOST_SERVER)
    }
}

#[cfg(test)]
#[path = "host_tools_tests.rs"]
mod tests;
