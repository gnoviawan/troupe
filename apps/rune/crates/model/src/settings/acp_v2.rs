//! "ACP v2 (preview)": the agents the host offers the next protocol version to. The host reads
//! the list when an agent starts. Port of `acp-v2-agents.ts` and `takesAcpV2` of
//! `acp-registry.ts`.

use serde_json::Value;

/// The `settings/app` field: config ids. Absent means none.
pub const SETTING: &str = "acpV2Agents";

/// The registry agents whose ACP v2 Troupe was tried with.
#[must_use]
pub fn is_offered(registry_id: &str) -> bool {
    matches!(registry_id, "claude-acp" | "codex-acp")
}

/// Whether `agents`, the stored field, lists `config_id`.
#[must_use]
pub fn is_on(agents: &Value, config_id: &str) -> bool {
    agents.as_array().is_some_and(|agents| agents.iter().any(|agent| agent == config_id))
}

/// `agents` with ACP v2 on or off for `config_id`.
#[must_use]
pub fn with(agents: &Value, config_id: &str, on: bool) -> Value {
    let others = agents.as_array().into_iter().flatten().filter(|agent| *agent != config_id).cloned();
    others.chain(on.then(|| Value::from(config_id))).collect()
}

#[cfg(test)]
#[path = "acp_v2_tests.rs"]
mod tests;
