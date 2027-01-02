//! Auth for Claude sessions that load no settings files.
//!
//! A headless session opens with `settingSources: []`, so that no saved hook
//! or allow rule applies. That also drops the credentials and provider setup
//! of the user's `settings.json`. This carries those over, and nothing else:
//! the helper commands that produce credentials (the list of the adapter's
//! `cliProbeOptions`, without the telemetry one) and the auth and provider
//! variables of `env`.
//!
//! The values go into the `session/new` line after it was traced. Variables
//! travel in `options.env`, the environment of the Claude child, because
//! adapters before 0.109 put `options.settings` on its command line.

use std::path::PathBuf;

use agent_client_protocol::v1::schema::McpServer;
use serde_json::{Map, Value};

use crate::acp::claude_agent::{is_auth_env, StripScope, CLAUDE_API_KEY_LAUNCH};

const HELPERS: &[&str] = &[
    "apiKeyHelper",
    "customHeadersHelper",
    "proxyAuthHelper",
    "awsCredentialExport",
    "awsAuthRefresh",
    "gcpAuthRefresh",
];
/// A larger settings file is not one a person wrote.
const MAX_SETTINGS_BYTES: u64 = 4 * 1024 * 1024;
/// Linux refuses one environment entry over 128 KiB.
const MAX_VALUE_BYTES: usize = 32 * 1024;

/// Where one Claude agent keeps the user's settings. Holds no secret itself.
pub(super) struct OneshotAuth {
    settings: PathBuf,
}

impl OneshotAuth {
    /// `None` in API-key mode, where the host's key is the only credential.
    pub(super) fn of(server: &McpServer) -> Option<Self> {
        let McpServer::Stdio(stdio) = server else {
            return None;
        };
        let own = |name: &str| {
            stdio
                .env
                .iter()
                .find(|var| var.name == name)
                .map(|var| var.value.clone())
        };
        if own(CLAUDE_API_KEY_LAUNCH).is_some() {
            return None;
        }
        let var = |name: &str| {
            own(name)
                .or_else(|| std::env::var(name).ok())
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let dir = var("CLAUDE_CONFIG_DIR").or_else(|| Some(var(home)?.join(".claude")))?;
        Some(Self {
            settings: dir.join("settings.json"),
        })
    }

    /// `line` with the auth settings added when it opens an isolated session.
    pub(super) fn carry(&self, line: String) -> String {
        if !line.contains("\"settingSources\"") || !line.contains("\"session/new\"") {
            return line;
        }
        let Ok(mut frame) = serde_json::from_str::<Value>(&line) else {
            return line;
        };
        if frame.get("method").and_then(Value::as_str) != Some("session/new") {
            return line;
        }
        let Some(options) = frame
            .pointer_mut("/params/_meta/claudeCode/options")
            .and_then(Value::as_object_mut)
        else {
            return line;
        };
        let isolated = options
            .get("settingSources")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty);
        if !isolated {
            return line;
        }
        let Some(user) = self.read() else {
            return line;
        };
        let carried = merge(options, &user);
        if carried == 0 {
            return line;
        }
        log::info!("[acp-claude] carried {carried} auth settings into an isolated session");
        frame.to_string()
    }

    fn read(&self) -> Option<Map<String, Value>> {
        let meta = std::fs::metadata(&self.settings).ok()?;
        if !meta.is_file() || meta.len() > MAX_SETTINGS_BYTES {
            log::warn!(
                "[acp-claude] skipped the user's settings.json: not a readable settings file"
            );
            return None;
        }
        let text = std::fs::read_to_string(&self.settings).ok()?;
        match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(Value::Object(settings)) => Some(settings),
            // The parse error can quote the file, so it is not logged.
            _ => {
                log::warn!("[acp-claude] skipped the user's settings.json: not a JSON object");
                None
            }
        }
    }
}

fn usable(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= MAX_VALUE_BYTES && !text.contains('\0'))
}

fn object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> Option<&'a mut Map<String, Value>> {
    parent
        .entry(key)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
}

/// Add what `user` holds for auth under what `options` already sets. Returns
/// how many entries were added.
fn merge(options: &mut Map<String, Value>, user: &Map<String, Value>) -> usize {
    let mut carried = 0;
    let mut add = |target: &mut Map<String, Value>, key: &str, value: Value| {
        if !target.contains_key(key) {
            target.insert(key.to_string(), value);
            carried += 1;
        }
    };

    let mut settings = Map::new();
    for key in HELPERS {
        if let Some(helper) = user.get(*key).and_then(usable) {
            settings.insert((*key).to_string(), helper.into());
        }
    }
    // Provider model ids, such as Bedrock inference profiles.
    if let Some(overrides) = user.get("modelOverrides").and_then(Value::as_object) {
        if !overrides.is_empty() && overrides.values().all(|id| usable(id).is_some()) {
            settings.insert("modelOverrides".to_string(), overrides.clone().into());
        }
    }
    if !settings.is_empty() {
        if let Some(target) = object(options, "settings") {
            for (key, value) in settings {
                add(target, &key, value);
            }
        }
    }

    let env: Vec<(&String, &str)> = user
        .get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, _)| is_auth_env(name) || StripScope::Linked.strips(name))
        .filter_map(|(name, value)| Some((name, usable(value)?)))
        .collect();
    if !env.is_empty() {
        if let Some(target) = object(options, "env") {
            for (name, value) in env {
                add(target, name, value.into());
            }
        }
    }
    carried
}

#[cfg(test)]
#[path = "claude_oneshot_tests.rs"]
mod tests;
