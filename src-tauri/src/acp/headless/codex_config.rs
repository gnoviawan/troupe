//! Two ways out that Codex has by default: it searches the web on its own and
//! never asks, and with a ChatGPT login it loads the apps connected to that
//! account, whose tools it asks about only in part. It reads any file unasked
//! too, so in a step without `execute` the host turns both off.
//!
//! codex-acp hands the JSON of [`CODEX_CONFIG`] to each session, above the
//! user's and the project's own config. Only a managed config of the old kind
//! stands above it.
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

/// Codex's switch for connected apps and its old name, which Codex reads last,
/// so one in the user's own config would turn them on again.
const APPS: [&str; 2] = ["apps", "connectors"];

/// Start `config` with the web search and the connected apps off when it is
/// Codex and `tools` does not have `execute`. The rest of the value stays: the
/// one of `config`, else the one the process gets from the host. The error says
/// why it cannot be.
pub(crate) fn turn_off(
    config: &mut AgentConfig,
    tools: &ToolAllowlist,
) -> Result<(), &'static str> {
    let agent = registry_id(config.config_id.as_deref().unwrap_or_default());
    // `fetch` does not count: Codex gets it only together with `execute`.
    if agent != "codex-acp" || tools.allows(ToolKind::Execute) {
        return Ok(());
    }
    let own = take_own(&mut config.env, cfg!(windows));
    let host = std::env::var_os(CODEX_CONFIG);
    let value = set(own, host).and_then(|value| closed(&value)).ok_or(
        "the environment variable CODEX_CONFIG is not a JSON object, or its `features` is not one, so Codex's web search and connected apps, which may act without asking, cannot be turned off; correct the variable, allow running commands (full access), or use another agent",
    )?;
    config.env.insert(CODEX_CONFIG.to_string(), value);
    Ok(())
}

/// The value in `env`, taken out of it. On Windows a name in other letter case
/// is the same variable, so none of those may stay beside the new one.
fn take_own(env: &mut HashMap<String, String>, ignore_case: bool) -> Option<String> {
    let is_ours = |name: &str| {
        name == CODEX_CONFIG || (ignore_case && name.eq_ignore_ascii_case(CODEX_CONFIG))
    };
    let mut names: Vec<String> = env.keys().filter(|name| is_ours(name)).cloned().collect();
    // The exact name counts before the others.
    names.sort_by_key(|name| (name != CODEX_CONFIG, name.clone()));
    let mut values = names.iter().filter_map(|name| env.remove(name));
    let first = values.next();
    values.for_each(drop);
    first
}

/// The value the agent would start with, empty for none. `None` when it is not
/// text.
fn set(own: Option<String>, host: Option<OsString>) -> Option<String> {
    match own {
        // As at the spawn, but the whole value may come from a variable.
        Some(value) => {
            let base = crate::acp::agent_process::host_env();
            Some(expand_env_references(&value, &base, cfg!(windows)))
        }
        None => host.unwrap_or_default().into_string().ok(),
    }
}

/// `value`, the JSON of a Codex config, with the search and the apps off.
fn closed(value: &str) -> Option<String> {
    let mut config: Map<String, Value> = match value {
        "" => Map::new(),
        value => serde_json::from_str(value).ok()?,
    };
    config.insert("web_search".to_string(), json!("disabled"));
    let features = config.entry("features").or_insert_with(|| json!({}));
    let features = features.as_object_mut()?;
    for name in APPS {
        features.insert(name.to_string(), json!(false));
    }
    // A key may also be a path, which would count beside the object.
    for name in APPS {
        config.remove(&format!("features.{name}"));
    }
    // The spawn expands `$NAME` and `%NAME%`. That is done here, so a sign that
    // is left is meant as such. In JSON both only stand in strings.
    let value = Value::Object(config).to_string();
    Some(value.replace('$', "\\u0024").replace('%', "\\u0025"))
}

#[cfg(test)]
#[path = "codex_config_tests.rs"]
mod tests;
