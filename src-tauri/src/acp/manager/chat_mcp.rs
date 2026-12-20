//! A chat's saved MCP server list, on the manager side.
//!
//! A client sends a chat's MCP servers as full configs on `create_session`,
//! `load_session` and `resume_session`. The host maps each one back to its
//! entry in the host's MCP server list and saves only the entry ids on the
//! chat's record (`SessionPersistence::set_chat_mcp_server_ids`): env and
//! headers can hold secrets. The built-in `troupe` server and OAuth headers
//! are added by the host when a session opens and are never saved. A config
//! maps only to an entry with the same credential values, compared in
//! memory, so a chat never picks up another account's server.
//!
//! [`AcpManager::mcp_servers_for_chat`] turns the saved ids back into
//! configs from the current list. A reopen without a client list
//! (`load_session_with`, `resume_session_with`) and a sub-agent child use
//! it, and the configs then go through the same OAuth injection and
//! transport gate as a client list.

use agent_client_protocol::schema::v1::McpServer;
use serde_json::{json, Value};

use super::{gate_mcp_servers, AcpManager};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::session_persistence::{
    checked_mcp_server_ids, SessionPersistenceError, MAX_CHAT_MCP_SERVER_IDS,
};
use crate::automation::mcp::{find_server, McpServerEntry, ProjectMcpServers};

/// Name of the host's own MCP server (`gates::build_internal_plan_stdio`).
const HOST_SERVER_NAME: &str = "troupe";

/// Header the host adds for an OAuth login (`gates::oauth_header`), only to
/// an http or sse server that has no header of that name.
const OAUTH_HEADER: &str = "authorization";

/// Which server a config reaches: the transport, its command and args or its
/// url, and its env or headers by name and value. Values hold secrets, so a
/// `Launch` lives in memory only, to compare two configs: it is never saved
/// or logged, and has no `Debug`.
struct Launch {
    transport: String,
    target: Value,
    credentials: Vec<(String, String)>,
}

impl Launch {
    /// The credentials other than an OAuth header.
    fn without_oauth(&self) -> impl Iterator<Item = &(String, String)> {
        self.credentials
            .iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case(OAUTH_HEADER))
    }

    /// Whether a client's config with this launch is `entry`'s server. Every
    /// env var or header must match by name and value: the same command with
    /// another account's token is another server. The one exception is the
    /// OAuth header the host adds to an http or sse entry without one.
    fn reaches(&self, entry: &Launch) -> bool {
        self.transport == entry.transport
            && self.target == entry.target
            && (self.credentials == entry.credentials
                || (self.transport != "stdio"
                    && entry.without_oauth().count() == entry.credentials.len()
                    && self.without_oauth().eq(entry.credentials.iter())))
    }
}

/// The name and launch of `server`.
fn identity_of(server: &McpServer) -> Option<(String, Launch)> {
    let value = serde_json::to_value(server).ok()?;
    let name = value.get("name")?.as_str()?.trim().to_string();
    let transport = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("stdio")
        .to_string();
    let pairs = |field: &str| -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = value
            .get(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|pair| {
                let name = pair.get("name")?.as_str()?.to_string();
                let secret = pair.get("value").and_then(Value::as_str).unwrap_or("");
                Some((name, secret.to_string()))
            })
            .collect();
        pairs.sort();
        pairs
    };
    let (target, credentials) = if transport == "stdio" {
        let args = value.get("args").cloned().unwrap_or_else(|| json!([]));
        (json!([value.get("command"), args]), pairs("env"))
    } else {
        (
            value.get("url").cloned().unwrap_or(Value::Null),
            pairs("headers"),
        )
    };
    Some((
        name,
        Launch {
            transport,
            target,
            credentials,
        },
    ))
}

/// The registry ids a client's MCP list maps to, and how many of its servers
/// map to none.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Mapping {
    pub(crate) ids: Vec<String>,
    pub(crate) unmatched: usize,
}

/// The registry ids of `servers`, in order, each once. A server maps to the
/// one entry its launch reaches (credential values included); when several
/// entries share that launch, to the one of them with its name. A name alone
/// never maps (another entry may have taken it after an import renamed a
/// server), and an ambiguous launch maps to nothing. The host's `troupe` server is left out; every
/// other server that maps to nothing (a project's own server, a disabled or
/// renamed entry) counts as unmatched.
pub(crate) fn registry_ids_of(servers: &[McpServer], registry: &[McpServerEntry]) -> Mapping {
    let entries: Vec<(&McpServerEntry, Option<(String, Launch)>)> = registry
        .iter()
        .map(|entry| (entry, entry.acp_server().as_ref().and_then(identity_of)))
        .collect();
    let mut mapping = Mapping::default();
    let mut dropped = 0usize;
    for (name, launch) in servers.iter().filter_map(identity_of) {
        if name == HOST_SERVER_NAME {
            continue;
        }
        let same_launch: Vec<(&McpServerEntry, &str)> = entries
            .iter()
            .filter_map(|(entry, identity)| match identity {
                Some((entry_name, entry_launch)) if launch.reaches(entry_launch) => {
                    Some((*entry, entry_name.as_str()))
                }
                _ => None,
            })
            .collect();
        let picked = match same_launch.as_slice() {
            [(only, _)] => Some(*only),
            several => {
                let mut named = several.iter().filter(|(_, entry_name)| *entry_name == name);
                match (named.next(), named.next()) {
                    (Some((only, _)), None) => Some(*only),
                    _ => None,
                }
            }
        };
        let Some(entry) = picked else {
            mapping.unmatched += 1;
            continue;
        };
        if mapping.ids.contains(&entry.server_id) {
            continue;
        }
        if mapping.ids.len() == MAX_CHAT_MCP_SERVER_IDS {
            dropped += 1;
            continue;
        }
        mapping.ids.push(entry.server_id.clone());
    }
    if dropped > 0 {
        log::warn!(
            "[acp] an MCP list maps to more than {MAX_CHAT_MCP_SERVER_IDS} servers; {dropped} are not saved"
        );
    }
    mapping
}

/// `first`, then the ids of `rest` it lacks while there is room under
/// [`MAX_CHAT_MCP_SERVER_IDS`].
fn union(first: Vec<String>, rest: Vec<String>) -> Vec<String> {
    let mut ids = first;
    let mut dropped = 0usize;
    for id in rest {
        if ids.contains(&id) {
            continue;
        }
        if ids.len() == MAX_CHAT_MCP_SERVER_IDS {
            dropped += 1;
            continue;
        }
        ids.push(id);
    }
    if dropped > 0 {
        log::warn!(
            "[acp] a merged MCP server list is past {MAX_CHAT_MCP_SERVER_IDS} ids; {dropped} are not saved"
        );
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
    /// with. Only a client's own list is saved, never one the host built.
    /// When every server the client sent maps to an entry, the ids replace
    /// the saved list. When some do not (a project's own server, an entry
    /// renamed or switched off for now), the identified ids are added after
    /// the saved list while there is room, and no saved id is dropped: only a
    /// complete mapping, or `set_chat_mcp_servers`, removes one. Skipped for
    /// a chat with no record (ephemeral or a sub-agent child) and on a host
    /// without a list.
    pub(super) async fn remember_chat_mcp(&self, session_id: &str, servers: &[McpServer]) {
        let Some(persistence) = self.persistence.as_deref() else {
            return;
        };
        let Some(registry) = self.mcp_registry_entries() else {
            log::debug!("[acp] no MCP server list on this host; the chat's list is not saved");
            return;
        };
        let mapping = registry_ids_of(servers, &registry);
        let ids = if mapping.unmatched == 0 {
            mapping.ids
        } else {
            let saved = match persistence.chat_mcp_server_ids(session_id) {
                Ok(saved) => saved,
                Err(_) => return,
            };
            log::info!(
                "[acp] {} MCP servers session {} opened with are not in the host list; its saved ids are kept",
                mapping.unmatched,
                crate::logging::redact_session_id(session_id)
            );
            match saved {
                Some(saved) => union(saved, mapping.ids),
                None if mapping.ids.is_empty() => return,
                None => mapping.ids,
            }
        };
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
        if let Some(agent) = agent_id {
            self.keep_supported(session_id, agent, &mut servers);
        }
        log::info!(
            "[acp] session {} opens with {} saved MCP servers",
            crate::logging::redact_session_id(session_id),
            servers.len()
        );
        Some(servers)
    }

    /// Drop the servers whose transport `agent_id` cannot take, logged.
    fn keep_supported(&self, session_id: &str, agent_id: &AgentId, servers: &mut Vec<McpServer>) {
        let Ok(caps) = self.capabilities(agent_id) else {
            return;
        };
        let before = servers.len();
        servers.retain(|server| gate_mcp_servers(&caps, std::slice::from_ref(server)).is_ok());
        if servers.len() < before {
            log::warn!(
                "[acp] session {} skips {} MCP servers whose transport the agent does not support",
                crate::logging::redact_session_id(session_id),
                before - servers.len()
            );
        }
    }

    /// The servers a child of `session_id` inherits: the chat's saved list
    /// when it has a record, else the list the live session was opened with
    /// (a sub-agent child, or a chat on a host without history). `None` when
    /// it has neither.
    async fn inheritable(&self, session_id: &str, child_agent: &AgentId) -> Option<Vec<McpServer>> {
        let recorded = self
            .persistence
            .as_deref()
            .is_some_and(|persistence| persistence.chat_mcp_server_ids(session_id).is_ok());
        if recorded {
            return self
                .mcp_servers_for_chat(session_id, Some(child_agent))
                .await;
        }
        let mut servers = self
            .recipes
            .lock()
            .get(&SessionId(session_id.to_string()))?
            .mcp_servers
            .clone()?;
        servers
            .retain(|server| identity_of(server).is_none_or(|(name, _)| name != HOST_SERVER_NAME));
        self.keep_supported(session_id, child_agent, &mut servers);
        Some(servers)
    }

    /// The MCP servers a sub-agent child of `parent` starts or reloads
    /// with: what `parent` passes on (its saved list, or for a parent with
    /// no record the list its live session opened with), else the root
    /// chat's, else none. A sub-agent profile has no MCP list of its own
    /// yet; one would replace this inherited list at the orchestrator's call.
    pub(crate) async fn mcp_servers_for_child(
        &self,
        parent: &str,
        root: &str,
        child_agent: &AgentId,
    ) -> Vec<McpServer> {
        if let Some(list) = self.inheritable(parent, child_agent).await {
            return list;
        }
        if root != parent {
            if let Some(list) = self.inheritable(root, child_agent).await {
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
