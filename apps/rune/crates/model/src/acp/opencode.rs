//! OpenCode 2 behind the host's adapter (`acp::vendor::opencode` of the host).
//!
//! Behavior that differs from the ported store keys off [`State::is_opencode`], which only
//! the host's mark on an agent's capabilities turns on.

use serde_json::Value;

use super::State;
use super::types::Object;
use crate::selector::aliases::{REGISTRY_PREFIX, canonical_agent_id};

/// The key under `capabilities._meta` where the host notes that its adapter runs.
pub const CAPABILITY: &str = "troupe/opencode";
/// The key under a tool call's `_meta` with what the host read of an OpenCode tool.
pub const TOOL_META: &str = "troupe/opencodeTool";
/// The key under a prompt text block's `_meta`: context Troupe added.
pub const CONTEXT_META: &str = "troupe/context";
/// The mode in which OpenCode asks before it acts.
pub const ASK_MODE: &str = "troupe-ask";

/// What the host notes in `capabilities`.
#[must_use]
pub fn capability(capabilities: &Value) -> Option<&Value> {
    capabilities.get("_meta")?.get(CAPABILITY).filter(|c| c.is_object())
}

/// What the host read of the OpenCode tool behind `call`.
#[must_use]
pub fn tool(call: &Object) -> Option<&Object> {
    call.get("_meta")?.get(TOOL_META)?.as_object()
}

fn program(command: &str) -> String {
    let name = command.rsplit(['/', '\\']).next().unwrap_or(command).to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".ps1"] {
        if let Some(stem) = name.strip_suffix(suffix) {
            return stem.to_owned();
        }
    }
    name
}

/// Whether a stored agent config launches OpenCode, as the host's `is_opencode` tells.
#[must_use]
pub fn is_config(config_id: &str, config: Option<&Object>) -> bool {
    if config_id.starts_with(REGISTRY_PREFIX) && canonical_agent_id(config_id) == "opencode" {
        return true;
    }
    let Some(config) = config else { return false };
    let args: Vec<&str> = config.get("args").and_then(Value::as_array).map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect());
    let command = config.get("command").and_then(Value::as_str).unwrap_or_default();
    args.contains(&"acp")
        && (matches!(program(command).as_str(), "opencode" | "opencode2") || args.iter().any(|a| *a == "@opencode/cli" || a.starts_with("@opencode/cli@")))
}

impl State {
    /// What the host notes of agent `agent_id` when its OpenCode adapter runs.
    #[must_use]
    pub fn opencode_agent(&self, agent_id: &str) -> Option<&Value> {
        capability(self.agents.get(agent_id)?.get("capabilities")?)
    }

    /// Whether the chat runs on OpenCode behind the host's adapter.
    #[must_use]
    pub fn is_opencode(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|s| self.opencode_agent(&s.agent_id).is_some())
    }

    /// Whether a live agent of `config_id` runs behind the host's OpenCode adapter.
    #[must_use]
    pub fn opencode_live(&self, config_id: &str) -> bool {
        self.config_to_live_agent
            .iter()
            .filter(|(key, _)| key.split('\0').next() == Some(config_id))
            .any(|(_, agent)| agent.as_str().is_some_and(|a| self.opencode_agent(a).is_some()))
    }

    /// Whether `config_id` launches OpenCode, running or not.
    #[must_use]
    pub fn opencode_config(&self, config_id: &str) -> bool {
        is_config(config_id, super::spawn_env::find_stored_agent_config(&self.agent_configs, config_id))
    }
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;

#[path = "opencode_turns.rs"]
pub mod turns;
