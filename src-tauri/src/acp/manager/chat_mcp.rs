//! A chat's saved MCP server list, on the manager side.
//!
//! A client sends a chat's MCP servers as full configs on `create_session`,
//! `load_session` and `resume_session`. The host maps each one back to its
//! entry in the host's MCP server list and saves only the entry ids on the
//! chat's record (`SessionPersistence::set_chat_mcp_server_ids`): env and
//! headers can hold secrets. The built-in `troupe` server and OAuth headers
//! are added by the host when a session opens and are never saved.
//!
//! [`AcpManager::mcp_servers_for_chat`] turns the saved ids back into
//! configs from the current list. A reopen without a client list
//! (`load_session_with`, `resume_session_with`) and a sub-agent child use
//! it, and the configs then go through the same OAuth injection and
//! transport gate as a client list.

use agent_client_protocol::schema::v1::McpServer;
use serde_json::Value;

use super::{gate_mcp_servers, AcpManager};
use crate::acp::config::AgentId;
use crate::acp::session_persistence::{
    checked_mcp_server_ids, SessionPersistenceError, MAX_CHAT_MCP_SERVER_IDS,
};
use crate::automation::mcp::{find_server, McpServerEntry, ProjectMcpServers};

/// Name of the host's own MCP server (`gates::build_internal_plan_stdio`).
const HOST_SERVER_NAME: &str = "troupe";

/// How a server is reached: its transport and command line or url. Env and
/// headers are left out, so a server whose OAuth header the host injected
/// still matches its registry entry.
#[derive(Debug, PartialEq, Eq)]
struct Launch {
    name: String,
    transport: String,
    target: Value,
}

fn launch_of(server: &McpServer) -> Option<Launch> {
    let value = serde_json::to_value(server).ok()?;
    let name = value.get("name")?.as_str()?.trim().to_string();
    let transport = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("stdio")
        .to_string();
    let target = if transport == "stdio" {
        serde_json::json!([value.get("command"), value.get("args")])
    } else {
        value.get("url").cloned().unwrap_or(Value::Null)
    };
    Some(Launch {
        name,
        transport,
        target,
    })
}

/// The registry ids of `servers`, in order, each once. A server matches the
/// entry with its name and launch, else the one entry with its name. The
/// host's `troupe` server and a server no entry matches (a project's own
/// legacy server) are left out.
pub(crate) fn registry_ids_of(servers: &[McpServer], registry: &[McpServerEntry]) -> Vec<String> {
    let entries: Vec<(&McpServerEntry, Option<Launch>)> = registry
        .iter()
        .map(|entry| (entry, entry.acp_server().as_ref().and_then(launch_of)))
        .collect();
    let mut ids: Vec<String> = Vec::new();
    for launch in servers.iter().filter_map(launch_of) {
        if launch.name == HOST_SERVER_NAME {
            continue;
        }
        let exact = entries
            .iter()
            .find(|(_, entry)| entry.as_ref() == Some(&launch))
            .map(|(entry, _)| *entry);
        let by_name = || {
            let mut named = registry.iter().filter(|entry| entry.name == launch.name);
            match (named.next(), named.next()) {
                (Some(only), None) => Some(only),
                _ => None,
            }
        };
        let Some(entry) = exact.or_else(by_name) else {
            continue;
        };
        if !ids.contains(&entry.server_id) && ids.len() < MAX_CHAT_MCP_SERVER_IDS {
            ids.push(entry.server_id.clone());
        }
    }
    ids
}

/// The configs of `ids` from `registry`, in order, each once, and the ids
/// that name no enabled entry (deleted, disabled or malformed). An alias the
/// import recorded resolves to its kept entry.
pub(crate) fn resolve_ids(
    ids: &[String],
    registry: &[McpServerEntry],
) -> (Vec<McpServer>, Vec<String>) {
    let mut servers: Vec<McpServer> = Vec::new();
    let mut picked: Vec<&str> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for id in ids {
        match find_server(registry, id) {
            Some(entry) if picked.contains(&entry.server_id.as_str()) => {}
            Some(entry) => match entry.acp_server() {
                Some(server) => {
                    picked.push(&entry.server_id);
                    servers.push(server);
                }
                None => missing.push(id.clone()),
            },
            None => missing.push(id.clone()),
        }
    }
    (servers, missing)
}

impl AcpManager {
    /// Use `registry` as the host's MCP server list instead of the installed
    /// automation service's. The first call wins.
    pub fn set_mcp_registry(&self, registry: ProjectMcpServers) {
        if self.mcp_registry.set(registry).is_err() {
            log::warn!("[acp] an MCP server list was already set on this manager");
        }
    }

    /// The enabled entries of the host's MCP server list; `None` on a host
    /// that has no list to read.
    fn mcp_registry_entries(&self) -> Option<Vec<McpServerEntry>> {
        if let Some(registry) = self.mcp_registry.get() {
            return Some(registry(""));
        }
        crate::automation::service::installed().map(|service| service.engine().mcp().servers(""))
    }

    /// Save the registry ids of the MCP list a client opened `session_id`
    /// with. Skipped for a chat with no record (ephemeral or a sub-agent
    /// child), on a host without a list, and when the client sent servers of
    /// which none is in the list, so a list the host cannot read right now
    /// does not wipe the saved one.
    pub(super) async fn remember_chat_mcp(&self, session_id: &str, servers: &[McpServer]) {
        let Some(persistence) = self.persistence.as_deref() else {
            return;
        };
        let Some(registry) = self.mcp_registry_entries() else {
            log::debug!("[acp] no MCP server list on this host; the chat's list is not saved");
            return;
        };
        let ids = registry_ids_of(servers, &registry);
        let sent = servers
            .iter()
            .filter_map(launch_of)
            .filter(|launch| launch.name != HOST_SERVER_NAME)
            .count();
        if ids.is_empty() && sent > 0 {
            log::info!(
                "[acp] none of the {sent} MCP servers session {} opened with is in the host list; its saved list stays",
                crate::logging::redact_session_id(session_id)
            );
            return;
        }
        match persistence
            .set_chat_mcp_server_ids(session_id, Some(ids))
            .await
        {
            Ok(_) | Err(SessionPersistenceError::SessionNotFound) => {}
            Err(error) => log::warn!(
                "[acp] saving the MCP server list of session {} failed: {error}",
                crate::logging::redact_session_id(session_id)
            ),
        }
    }

    /// The MCP servers `session_id` runs with when the host opens it without
    /// a client list: its saved ids resolved against the host's current MCP
    /// server list. `None` when the chat has no saved list (or no record), or
    /// the host has no list: the caller then opens it as before. Ids that
    /// name no enabled entry are skipped and logged, and so is a server whose
    /// transport `agent_id` cannot take, so the session still opens. The
    /// configs carry no OAuth header; the session open adds it and gates
    /// the transports, as for a client list.
    pub async fn mcp_servers_for_chat(
        &self,
        session_id: &str,
        agent_id: Option<&AgentId>,
    ) -> Option<Vec<McpServer>> {
        let persistence = self.persistence.as_deref()?;
        let ids = persistence.chat_mcp_server_ids(session_id).ok()??;
        let Some(registry) = self.mcp_registry_entries() else {
            log::warn!(
                "[acp] session {} has a saved MCP server list but this host has no list to read it from",
                crate::logging::redact_session_id(session_id)
            );
            return None;
        };
        let (mut servers, missing) = resolve_ids(&ids, &registry);
        if !missing.is_empty() {
            log::warn!(
                "[acp] session {} skips {} saved MCP servers that are gone or disabled",
                crate::logging::redact_session_id(session_id),
                missing.len()
            );
        }
        if let Some(caps) = agent_id.and_then(|agent| self.capabilities(agent).ok()) {
            let before = servers.len();
            servers.retain(|server| gate_mcp_servers(&caps, std::slice::from_ref(server)).is_ok());
            if servers.len() < before {
                log::warn!(
                    "[acp] session {} skips {} saved MCP servers whose transport the agent does not support",
                    crate::logging::redact_session_id(session_id),
                    before - servers.len()
                );
            }
        }
        log::info!(
            "[acp] session {} opens with {} saved MCP servers",
            crate::logging::redact_session_id(session_id),
            servers.len()
        );
        Some(servers)
    }

    /// The MCP servers a sub-agent child of `parent` starts with: the
    /// parent chat's saved list, else the root chat's (a nested child's
    /// parent is itself a child, which has no record), else none. A
    /// sub-agent profile has no MCP list of its own yet; one would replace
    /// this inherited list at the orchestrator's call.
    pub(crate) async fn mcp_servers_for_child(
        &self,
        parent: &str,
        root: &str,
        child_agent: &AgentId,
    ) -> Vec<McpServer> {
        if let Some(list) = self.mcp_servers_for_chat(parent, Some(child_agent)).await {
            return list;
        }
        if root != parent {
            if let Some(list) = self.mcp_servers_for_chat(root, Some(child_agent)).await {
                return list;
            }
        }
        Vec::new()
    }

    /// The saved MCP server ids of a chat (`get_chat_mcp_servers`).
    pub fn chat_mcp_server_ids(
        &self,
        session_id: &str,
    ) -> Result<Option<Vec<String>>, ChatMcpError> {
        let persistence = self
            .persistence
            .as_deref()
            .ok_or(ChatMcpError::Unavailable)?;
        persistence
            .chat_mcp_server_ids(session_id)
            .map_err(ChatMcpError::from)
    }

    /// Replace a chat's saved MCP server ids (`set_chat_mcp_servers`);
    /// `None` forgets the list. The ids are checked (see
    /// `checked_mcp_server_ids`) but not looked up: an id the list does not
    /// hold yet is kept and skipped when the chat opens. Applies on the
    /// chat's next launch or reopen; a live session keeps its servers.
    pub async fn set_chat_mcp_server_ids(
        &self,
        session_id: &str,
        ids: Option<Vec<String>>,
    ) -> Result<Option<Vec<String>>, ChatMcpError> {
        let persistence = self
            .persistence
            .as_deref()
            .ok_or(ChatMcpError::Unavailable)?;
        let ids = ids
            .map(checked_mcp_server_ids)
            .transpose()
            .map_err(|error| ChatMcpError::Invalid(error.to_string()))?;
        persistence
            .set_chat_mcp_server_ids(session_id, ids.clone())
            .await
            .map_err(ChatMcpError::from)?;
        Ok(ids)
    }
}

/// Why a read or write of a chat's saved list was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatMcpError {
    /// The host keeps no chat records.
    Unavailable,
    /// The ids break the bounds (see `checked_mcp_server_ids`).
    Invalid(String),
    /// No chat record with that id.
    NotFound,
    /// The record could not be written.
    Failed(String),
}

impl From<SessionPersistenceError> for ChatMcpError {
    fn from(error: SessionPersistenceError) -> Self {
        match error {
            SessionPersistenceError::SessionNotFound => Self::NotFound,
            other => Self::Failed(other.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "chat_mcp_tests.rs"]
mod tests;
