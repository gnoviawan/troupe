//! OpenCode binaries the user installed outside Troupe, and saved paths into
//! Troupe's install folder that an update left behind.

use serde_json::Value;

use super::aliases::{REGISTRY_PREFIX, canonical_agent_id};
use super::tabs::{StoredConfig, SupportedEntry};

const OPENCODE: &str = "opencode";

/// Whether the catalog agent `agent` runs a binary the user installed.
#[must_use]
pub fn is_external(agent: &Value) -> bool {
    agent.pointer("/installed/external").and_then(Value::as_bool) == Some(true)
}

fn installed_command(agent: &Value) -> Option<&str> {
    agent.pointer("/installed/command").and_then(Value::as_str).filter(|c| !c.trim().is_empty())
}

fn parts(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).filter(|part| !part.is_empty()).collect()
}

fn same_path(a: &str, b: &str) -> bool {
    a.trim() == b.trim() || (a.contains('\\') || b.contains('\\')) && parts(a) == parts(b)
}

/// Whether `path` lies in an OpenCode folder of a host's install root.
fn is_managed(path: &str) -> bool {
    let parts = parts(path);
    !parts.contains(&"..")
        && parts.windows(3).any(|w| w[0] == "acp-registry-binaries" && canonical_agent_id(w[1]) == OPENCODE)
}

/// Show the path the host starts for a saved OpenCode config whose managed
/// path is out of date. The host makes the same change at launch.
pub(super) fn follow_install(agent: &Value, config: &mut StoredConfig) {
    if agent.get("id").and_then(Value::as_str) != Some(OPENCODE) {
        return;
    }
    let Some(current) = installed_command(agent) else { return };
    if !is_managed(&config.command) || same_path(&config.command, current) {
        return;
    }
    config.command = current.to_owned();
    if config.args.is_empty() || config.args == ["acp"] {
        config.args = agent
            .pointer("/installed/args")
            .and_then(Value::as_array)
            .map(|args| args.iter().filter_map(|a| a.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
    }
    if let Some(raw) = config.raw.as_object_mut() {
        raw.insert("command".into(), Value::from(config.command.clone()));
        raw.insert("args".into(), Value::from(config.args.clone()));
    }
}

/// Mark `entry` as running an external binary: it shows that binary's
/// version and has no managed version to update. A saved path to another
/// binary shows no version, because nobody read that one.
pub(super) fn mark(agent: &Value, entry: &mut SupportedEntry) {
    if !is_external(agent) || !entry.config_id.starts_with(REGISTRY_PREFIX) {
        return;
    }
    let same = match (&entry.config, installed_command(agent)) {
        (Some(config), Some(command)) => same_path(&config.command, command),
        _ => false,
    };
    let version = agent
        .pointer("/installed/externalVersion")
        .and_then(Value::as_str)
        .filter(|_| same)
        .unwrap_or_default()
        .to_owned();
    entry.version.clone_from(&version);
    entry.installed_version = None;
    entry.external_version = Some(version);
}

#[cfg(test)]
#[path = "external_tests.rs"]
mod tests;
