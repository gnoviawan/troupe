//! Legacy ACP registry ids that name the same agent as a canonical id.
//!
//! `opencode-v2` was a separate opt-in while `opencode` was 1.x
//! (agentclientprotocol/registry#657). Both ids now ship the same OpenCode 2
//! binary. The registry keeps `opencode-v2` so old saved ids still resolve
//! (registry#764 names it "OpenCode (legacy ID)"). Troupe lists only `opencode`.
//!
//! Reuse, do not migrate. A saved config, chat, history session, or install
//! that still says `opencode-v2` resolves to OpenCode at read time. The files
//! on disk stay as they are. An `opencode` install wins when both installs
//! exist, unless it is 1.x and the legacy one is 2.x. When only `opencode-v2`
//! is installed, that binary is the OpenCode install.
//!
//! The map is `src/shared/acp-agent-aliases.json`. The renderer reads the same
//! file. Do not add a second id check beside this module.

use std::collections::HashMap;
use std::sync::LazyLock;

const ALIASES_JSON: &str = include_str!("../../../src/shared/acp-agent-aliases.json");

static ALIASES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(ALIASES_JSON).expect("acp agent alias map is valid JSON")
});

/// The canonical registry id. Unknown ids return themselves.
pub(crate) fn canonical_agent_id(id: &str) -> &str {
    ALIASES.get(id).map(String::as_str).unwrap_or(id)
}

/// True when `id` is a legacy alias and must not be listed as its own agent.
pub(crate) fn is_legacy_agent_id(id: &str) -> bool {
    ALIASES.contains_key(id)
}

/// Legacy ids that resolve to `canonical`.
pub(crate) fn legacy_ids_for(canonical: &str) -> Vec<&str> {
    ALIASES
        .iter()
        .filter(|(_, mapped)| mapped == &canonical)
        .map(|(alias, _)| alias.as_str())
        .collect()
}

const CONFIG_PREFIX: &str = "acp-registry:";

/// The canonical form of the config id `acp-registry:<id>` when that agent
/// has aliases. `None` for every other id: a bare custom id is no registry
/// agent.
fn family(config_id: &str) -> Option<&'static str> {
    let id = config_id.strip_prefix(CONFIG_PREFIX)?;
    ALIASES
        .get(id)
        .or_else(|| ALIASES.values().find(|canonical| *canonical == id))
        .map(String::as_str)
}

/// Every config id of `config_id`'s agent, the canonical one first. Empty
/// when the agent has no aliases.
pub(crate) fn config_ids(config_id: &str) -> Vec<String> {
    let Some(canonical) = family(config_id) else {
        return Vec::new();
    };
    let mut legacy = legacy_ids_for(canonical);
    legacy.sort_unstable();
    std::iter::once(canonical)
        .chain(legacy)
        .map(|id| format!("{CONFIG_PREFIX}{id}"))
        .collect()
}

/// Whether two config ids name one agent.
pub(crate) fn same_config(a: &str, b: &str) -> bool {
    a == b || family(a).is_some_and(|canonical| family(b) == Some(canonical))
}

/// Whether `config_id` is `acp-registry:<legacy id>`.
pub(crate) fn is_legacy_config(config_id: &str) -> bool {
    config_id
        .strip_prefix(CONFIG_PREFIX)
        .is_some_and(is_legacy_agent_id)
}

/// The item that stands for `config_id`'s agent: the one with the canonical
/// id, else one with a legacy id. An agent without aliases needs its exact id.
pub(crate) fn pick<'a, T>(
    items: &'a [T],
    config_id: &str,
    id_of: impl Fn(&'a T) -> &'a str,
) -> Option<&'a T> {
    let find = |id: &str| items.iter().find(|item| id_of(item) == id);
    if family(config_id).is_none() {
        return find(config_id);
    }
    config_ids(config_id).iter().find_map(|id| find(id))
}

/// The id a launch of `asked` runs under: `resolved` when that is another id
/// of the same agent.
pub(crate) fn resolved_id(asked: String, resolved: Option<&str>) -> String {
    match resolved {
        Some(id) if id != asked && same_config(id, &asked) => id.to_string(),
        _ => asked,
    }
}

#[cfg(test)]
mod tests;
