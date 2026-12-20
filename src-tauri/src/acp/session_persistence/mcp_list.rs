//! A chat's saved MCP server list: the ids of the entries of the host's MCP
//! server list (`shared/lww/acp/mcp-servers`) the chat runs with, kept on
//! its `metadata.json` as [`SessionMetadata::mcp_server_ids`].
//!
//! Ids only. A server's env and headers can hold secrets, so the configs are
//! resolved from the host list each time a chat opens (see
//! `AcpManager::mcp_servers_for_chat`) and never written here.
//! `SessionPersistence` is the sole writer of the field.

use serde::Deserializer;

use super::*;

/// Most ids one chat keeps.
pub const MAX_CHAT_MCP_SERVER_IDS: usize = 64;

/// Most characters of one id.
pub const MAX_CHAT_MCP_SERVER_ID_CHARS: usize = 200;

/// Why a list a client sent was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpListError {
    TooMany(usize),
    EmptyId,
    IdTooLong(usize),
}

impl std::fmt::Display for McpListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooMany(count) => write!(
                f,
                "a chat keeps at most {MAX_CHAT_MCP_SERVER_IDS} MCP servers; {count} were sent"
            ),
            Self::EmptyId => write!(f, "an MCP server id is empty"),
            Self::IdTooLong(chars) => write!(
                f,
                "an MCP server id is {chars} characters; the most is {MAX_CHAT_MCP_SERVER_ID_CHARS}"
            ),
        }
    }
}

/// A list a client sent, trimmed and with repeats dropped in order, or why
/// it is refused: more than [`MAX_CHAT_MCP_SERVER_IDS`] ids sent (repeats
/// count, so the check is bounded before any work), an empty id, or one
/// longer than [`MAX_CHAT_MCP_SERVER_ID_CHARS`].
pub fn checked_ids(ids: Vec<String>) -> std::result::Result<Vec<String>, McpListError> {
    if ids.len() > MAX_CHAT_MCP_SERVER_IDS {
        return Err(McpListError::TooMany(ids.len()));
    }
    let mut kept: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        let id = id.trim();
        if id.is_empty() {
            return Err(McpListError::EmptyId);
        }
        let chars = id.chars().count();
        if chars > MAX_CHAT_MCP_SERVER_ID_CHARS {
            return Err(McpListError::IdTooLong(chars));
        }
        if !kept.iter().any(|k| k == id) {
            kept.push(id.to_string());
        }
    }
    Ok(kept)
}

/// The usable part of a stored list: string ids only, trimmed, non-empty, at
/// most [`MAX_CHAT_MCP_SERVER_ID_CHARS`] characters, each once, the first
/// [`MAX_CHAT_MCP_SERVER_IDS`]. What is dropped is logged by count.
pub(super) fn usable_ids(values: Vec<Value>) -> Vec<String> {
    let total = values.len();
    let mut kept: Vec<String> = Vec::new();
    for value in values {
        let Some(id) = value.as_str().map(str::trim) else {
            continue;
        };
        if id.is_empty()
            || id.chars().count() > MAX_CHAT_MCP_SERVER_ID_CHARS
            || kept.iter().any(|k| k == id)
        {
            continue;
        }
        if kept.len() == MAX_CHAT_MCP_SERVER_IDS {
            break;
        }
        kept.push(id.to_string());
    }
    if kept.len() < total {
        log::warn!(
            "[acp-history] a saved MCP server list kept {} of {} ids (bad, repeated or past the limit)",
            kept.len(),
            total
        );
    }
    kept
}

/// Serde reader of [`SessionMetadata::mcp_server_ids`]: a list goes through
/// [`usable_ids`]; `null` is no list; any other shape is logged and read as
/// no list, so a damaged field never makes the chat unloadable.
pub(super) fn deserialize_ids<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::Array(values) => Ok(Some(usable_ids(values))),
        _ => {
            log::warn!("[acp-history] a saved MCP server list is not a list; ignoring it");
            Ok(None)
        }
    }
}

impl SessionPersistence {
    /// The chat's saved MCP server ids; `Ok(None)` when it has no list.
    pub fn chat_mcp_server_ids(&self, session_id: &str) -> Result<Option<Vec<String>>> {
        self.with_metadata(session_id, |metadata| metadata.mcp_server_ids.clone())
    }

    /// Save `ids` as the chat's MCP server list (`None` forgets it). The ids
    /// go through [`usable_ids`]. Returns `Ok(false)` when the list is
    /// unchanged; an unknown chat (ephemeral, or deleted) is
    /// `SessionNotFound`. Written to `metadata.json` under the entry lock,
    /// as `update_session_cwd` does, so a writer flush cannot lose it.
    pub async fn set_chat_mcp_server_ids(
        &self,
        session_id: &str,
        ids: Option<Vec<String>>,
    ) -> Result<bool> {
        let ids = ids.map(|ids| usable_ids(ids.into_iter().map(Value::String).collect()));
        let entry = self
            .inner
            .catalog
            .lock()
            .get(session_id)
            .cloned()
            .ok_or(SessionPersistenceError::SessionNotFound)?;
        let count = {
            let mut metadata = entry.lock();
            if metadata.mcp_server_ids == ids {
                return Ok(false);
            }
            let previous = std::mem::replace(&mut metadata.mcp_server_ids, ids);
            if let Err(error) = persist_metadata_at_root(&self.inner.root, &metadata) {
                metadata.mcp_server_ids = previous;
                return Err(error);
            }
            metadata.mcp_server_ids.as_ref().map(Vec::len)
        };
        log::info!(
            "[acp-history] saved the MCP server list of session {} ({})",
            crate::logging::redact_session_id(session_id),
            count.map_or_else(|| "cleared".to_string(), |n| format!("{n} ids"))
        );
        Ok(true)
    }
}
