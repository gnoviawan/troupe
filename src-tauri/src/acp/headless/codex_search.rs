//! Codex searches the web on its own, by default, and never asks. It reads any
//! file unasked too, so in a step without `execute` that search is a way out.
//! codex-acp hands the JSON of [`CODEX_CONFIG`] to each session, above the
//! user's and the project's own config, so there the host turns the search off.
//! Only a managed config of the old kind stands above it.
//!
//! The value may hold keys: it is never logged, nor named in an error.

use std::collections::HashMap;
use std::ffi::OsString;

use agent_client_protocol::schema::v1::ToolKind;
use serde_json::{json, Map, Value};

use crate::acp::approval_reach::registry_id;
use crate::acp::config::AgentConfig;
use crate::acp::session::ToolAllowlist;
use crate::pty::env_expand::expand_env_references;

pub(crate) const CODEX_CONFIG: &str = "CODEX_CONFIG";

/// Start `config` with the web search off when it is Codex and `tools` does not
/// have `execute`. The rest of the value stays: the one of `config`, else the
/// one the process gets from the host. The error says why it cannot be.
pub(crate) fn turn_off(
    config: &mut AgentConfig,
    tools: &ToolAllowlist,
) -> Result<(), &'static str> {
    let agent = registry_id(config.config_id.as_deref().unwrap_or_default());
    // `fetch` does not count: Codex gets it only together with `execute`.
    if agent != "codex-acp" || tools.allows(ToolKind::Execute) {
        return Ok(());
    }
    let host = std::env::var_os(CODEX_CONFIG);
    let value = set(&config.env, host).and_then(|value| without_search(&value)).ok_or(
        "the environment variable CODEX_CONFIG is not a JSON object, so Codex's web search, which never asks, cannot be turned off; correct the variable, allow running commands (full access), or use another agent",
    )?;
    config.env.insert(CODEX_CONFIG.to_string(), value);
    Ok(())
}

/// The value the agent would start with, empty for none. `None` when it is not
/// text.
fn set(env: &HashMap<String, String>, host: Option<OsString>) -> Option<String> {
    match env.get(CODEX_CONFIG) {
        // As at the spawn, but the whole value may come from a variable.
        Some(value) => {
            let base = crate::acp::agent_process::host_env();
            Some(expand_env_references(
                value,
                &base,
                cfg!(target_os = "windows"),
            ))
        }
        None => host.unwrap_or_default().into_string().ok(),
    }
}

/// `value`, the JSON of a Codex config, with the search off.
fn without_search(value: &str) -> Option<String> {
    let mut config: Map<String, Value> = match value {
        "" => Map::new(),
        value => serde_json::from_str(value).ok()?,
    };
    config.insert("web_search".to_string(), json!("disabled"));
    // The spawn expands `$NAME` and `%NAME%`. That is done here, so a sign that
    // is left is meant as such. In JSON both only stand in strings.
    let value = Value::Object(config).to_string();
    Some(value.replace('$', "\\u0024").replace('%', "\\u0025"))
}

#[cfg(test)]
#[path = "codex_search_tests.rs"]
mod tests;
