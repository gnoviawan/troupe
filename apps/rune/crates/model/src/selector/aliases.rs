//! Legacy ACP registry id aliases (`src/renderer/lib/agents/agent-aliases.ts`
//! and `canonicalAgentDisplayName` in `acp-registry.ts`).

use std::sync::OnceLock;

use serde_json::{Map, Value};

pub const REGISTRY_PREFIX: &str = "acp-registry:";

/// Legacy registry id -> canonical id, loaded from the shared alias file.
fn aliases() -> &'static Map<String, Value> {
    static ALIASES: OnceLock<Map<String, Value>> = OnceLock::new();
    ALIASES.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../../../src/shared/acp-agent-aliases.json"
        ))
        .expect("acp-agent-aliases.json is a JSON object")
    })
}

fn bare_agent_id(id: &str) -> &str {
    id.strip_prefix(REGISTRY_PREFIX).unwrap_or(id)
}

/// `registryConfigId`: `acp-registry:<agentId>`.
#[must_use]
pub fn registry_config_id(agent_id: &str) -> String {
    format!("{REGISTRY_PREFIX}{agent_id}")
}

/// `canonicalAgentId`: the canonical registry id for `id` (prefix stripped).
#[must_use]
pub fn canonical_agent_id(id: &str) -> &str {
    let bare = bare_agent_id(id);
    match aliases().get(bare).and_then(Value::as_str) {
        Some(canonical) if !canonical.is_empty() => canonical,
        _ => bare,
    }
}

/// `isLegacyAgentId`: true when `id` is a legacy alias, with or without the
/// `acp-registry:` prefix.
#[must_use]
pub fn is_legacy_agent_id(id: &str) -> bool {
    aliases().contains_key(bare_agent_id(id))
}

/// `registryAgentIdFromConfigs`: the registry agent id behind a saved config id.
/// A bare custom id such as `opencode` has no registry row, so it returns `None`.
#[must_use]
pub fn registry_agent_id_from_configs<'a>(ids: &[Option<&'a str>]) -> Option<&'a str> {
    for id in ids.iter().flatten() {
        if id.starts_with(REGISTRY_PREFIX) {
            return Some(canonical_agent_id(id));
        }
    }
    None
}

/// `legacyAgentIds`: legacy ids that resolve to `canonical_id`.
#[must_use]
pub fn legacy_agent_ids(canonical_id: &str) -> Vec<&'static str> {
    let bare = bare_agent_id(canonical_id);
    aliases()
        .iter()
        .filter_map(|(alias, target)| {
            (target.as_str() == Some(bare)).then_some(alias.as_str())
        })
        .collect()
}

/// `sameAgentId`: equal, or one is a legacy registry alias of the other
/// (`opencode-v2` and `acp-registry:opencode`). A bare custom id such as
/// `opencode` is not the registry agent `acp-registry:opencode`.
#[must_use]
pub fn same_agent_id(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if !is_legacy_agent_id(a) && !is_legacy_agent_id(b) {
        return false;
    }
    let left = (a.starts_with(REGISTRY_PREFIX) || is_legacy_agent_id(a))
        .then(|| canonical_agent_id(a));
    let right = (b.starts_with(REGISTRY_PREFIX) || is_legacy_agent_id(b))
        .then(|| canonical_agent_id(b));
    left.is_some() && left == right
}

/// `sameConfig` in `use-selector-panel-state.ts`: true when both ids name one
/// agent (including a legacy alias), or when both are absent.
#[must_use]
pub fn same_config(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(a), Some(b)) => same_agent_id(a, b),
        _ => false,
    }
}

/// `canonicalAgentDisplayName` in `acp-registry.ts`: canonical display name for
/// known legacy aliases, else `fallback`.
#[must_use]
pub fn canonical_agent_display_name(id: &str, fallback: &str) -> String {
    if !is_legacy_agent_id(id) {
        return fallback.to_owned();
    }
    match canonical_agent_id(id) {
        "opencode" => "OpenCode".to_owned(),
        _ => fallback.to_owned(),
    }
}
