//! The host's own tools a member may run without the user's word: each checks
//! the member itself, and what it starts is judged again when it acts.
//!
//! The host must know that a call is for its own server. A name says nothing:
//! a user can have a server called `troupe` in the agent's own settings. Only
//! Claude's adapter says where the server of a call comes from, so on any other
//! agent the host answers a request for these tools as it answers every
//! request. Codex sends none: it goes by the marks of a tool, and these are
//! marked closed or read-only.

use agent_client_protocol::v1::schema::{McpServer, Meta};

/// The name every agent gets the host's own MCP server under.
const HOST_SERVER: &str = "troupe";
/// Where Claude says a server comes from that the client gave the session.
const GIVEN_BY_CLIENT: &str = "dynamic";
const NEVER_ASK: [&str; 9] = [
    "mcp__troupe__crew_hand_off",
    "mcp__troupe__crew_until_done",
    "mcp__troupe__crew_look_back",
    "mcp__troupe__crew_projects",
    "mcp__troupe__crew_skill_read",
    "mcp__troupe__crew_skill_save",
    "mcp__troupe__crew_note_change",
    "mcp__troupe__crew_routine_propose",
    "mcp__troupe__crew_team_propose",
];

/// Whether a permission request is for one of the host's own tools that never
/// ask, by the `_meta` of its tool call. [`only_the_hosts`] sees to it that no
/// other server a client gives has the name.
#[must_use]
pub fn never_asks(meta: Option<&Meta>) -> bool {
    let claude = meta.and_then(|meta| meta.get("claudeCode"));
    let is = |path: &str, expected: &str| {
        let said = claude.and_then(|claude| claude.pointer(path));
        said.and_then(|said| said.as_str()) == Some(expected)
    };
    NEVER_ASK.iter().any(|tool| is("/toolName", tool))
        && is("/mcpServer/name", HOST_SERVER)
        && is("/mcpServer/source", GIVEN_BY_CLIENT)
}

/// The servers a session gets next to the host's: none under its name, which
/// would take its place in the agent.
#[must_use]
pub fn only_the_hosts(mut servers: Vec<McpServer>) -> Vec<McpServer> {
    let before = servers.len();
    servers.retain(|server| name_of(server) != Some(HOST_SERVER));
    if servers.len() < before {
        log::warn!("[mcp] a server named {HOST_SERVER} is left out: the host's own has that name");
    }
    servers
}

fn name_of(server: &McpServer) -> Option<&str> {
    match server {
        McpServer::Http(http) => Some(&http.name),
        McpServer::Sse(sse) => Some(&sse.name),
        McpServer::Stdio(stdio) => Some(&stdio.name),
        _ => None,
    }
}

#[cfg(test)]
#[path = "host_tools_tests.rs"]
mod tests;
