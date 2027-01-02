//! What Troupe adds to the `CODEX_CONFIG` of a Codex launch, and where that
//! launch keeps its Codex home.

use std::collections::HashMap;

use agent_client_protocol::v1::schema::EnvVariable;
use serde_json::{json, Map, Value};

use super::super::Env;

const CODEX_CONFIG: &str = "CODEX_CONFIG";
/// How long Codex keeps a thread, and the writer lock on it, after its last
/// client left. At 0 another process can open a closed chat at once.
const UNLOAD_DELAY: &str = "thread_unload_delay_secs";

// No `mcp_servers.<name>.tool_timeout_sec` here: `CODEX_CONFIG` holds for
// every session of the process, and Codex refuses a session that comes
// without that server ("invalid transport"). Ephemeral sessions and history
// imports come without the host's server.

/// The launch environment as the agent gets it, with Troupe's defaults merged
/// into `CODEX_CONFIG`.
pub(super) fn prepare(env: &mut Vec<EnvVariable>) -> Env {
    let base: HashMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    prepare_over(env, &base)
}

pub(super) fn prepare_over(env: &mut Vec<EnvVariable>, base: &HashMap<String, String>) -> Env {
    let mut seen = Env(env
        .iter()
        .map(|var| {
            let value = crate::pty::env_expand::expand_env_references(
                &var.value,
                base,
                cfg!(target_os = "windows"),
            );
            (var.name.clone(), value)
        })
        .collect());
    let given = seen
        .0
        .get(CODEX_CONFIG)
        .or_else(|| base.get(CODEX_CONFIG))
        .cloned()
        .unwrap_or_default();
    match merged(&given) {
        Ok(Some(config)) => {
            // The spawn expands references once more.
            let literal = config.replace('$', "\\u0024").replace('%', "\\u0025");
            env.retain(|var| var.name != CODEX_CONFIG);
            env.push(EnvVariable::new(CODEX_CONFIG, literal));
            seen.0.insert(CODEX_CONFIG.to_string(), config);
            log::info!("[acp-vendor] codex gets {UNLOAD_DELAY}=0 in {CODEX_CONFIG}");
        }
        Ok(None) => log::info!("[acp-vendor] {CODEX_CONFIG} sets {UNLOAD_DELAY} itself"),
        Err(()) => log::warn!("[acp-vendor] {CODEX_CONFIG} is not a JSON object; left as it is"),
    }
    seen
}

/// `given` with the defaults it lacks. `None` when it lacks none.
pub(super) fn merged(given: &str) -> Result<Option<String>, ()> {
    let mut config = if given.is_empty() {
        Map::new()
    } else {
        parse(given).ok_or(())?
    };
    if config.contains_key(UNLOAD_DELAY) {
        return Ok(None);
    }
    config.insert(UNLOAD_DELAY.to_string(), json!(0));
    Ok(Some(Value::Object(config).to_string()))
}

fn parse(config: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(config) {
        Ok(Value::Object(config)) => Some(config),
        _ => None,
    }
}

/// The MCP servers `CODEX_CONFIG` defines. An entry without a command or a
/// URL only holds settings for a server the client gives.
pub(super) fn defined_servers(env: &Env) -> Vec<String> {
    let Some(config) = env.get(CODEX_CONFIG).as_deref().and_then(parse) else {
        return Vec::new();
    };
    let transport = |key: &str| matches!(key, "command" | "url");
    let defines = |entry: &Value| {
        entry
            .as_object()
            .is_none_or(|entry| entry.keys().any(|key| transport(key)))
    };
    let mut names = Vec::new();
    for (key, value) in &config {
        if key == "mcp_servers" {
            for (name, entry) in value.as_object().into_iter().flatten() {
                if defines(entry) {
                    names.push(name.clone());
                }
            }
        } else if let Some(path) = key.strip_prefix("mcp_servers.") {
            let (name, field) = path.split_once('.').unwrap_or((path, ""));
            if transport(field) || (field.is_empty() && defines(value)) {
                names.push(name.to_string());
            }
        }
    }
    names
}

#[cfg(test)]
#[path = "codex_env_tests.rs"]
mod tests;
