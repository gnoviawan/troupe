//! A Pi session: `{"type":"message","id":…,"timestamp":…,"message":{"role":
//! "assistant","model":…,"usage":{…}}}`. Pi also writes usage on `usage`,
//! `compaction` and `branch_summary` entries and on tool results, and counts
//! all of them in its own totals. A fork or clone copies entries with their
//! ids and timestamps.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use super::{hashed, Request, Tokens};

/// The model of usage that names none.
const UNKNOWN_MODEL: &str = "unknown";

#[derive(Debug, Default)]
pub(super) struct State {
    /// The model the session uses now. Pi summarizes with it, and a summary
    /// entry names no model.
    model: Option<Arc<str>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    /// Absent in version 1 sessions.
    id: Option<String>,
    timestamp: DateTime<Utc>,
    message: Option<Message>,
    /// Of a `usage` entry.
    model: Option<String>,
    /// Of a `model_change` entry.
    model_id: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    role: String,
    model: Option<String>,
    /// The model that answered, when the provider names it.
    response_model: Option<String>,
    usage: Option<Usage>,
}

/// Pi's counts do not overlap. `reasoning` is part of `output` and
/// `cacheWrite1h` part of `cacheWrite`. Extensions write these too, so a
/// count can be a fraction.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Usage {
    input: Option<f64>,
    output: Option<f64>,
    cache_read: Option<f64>,
    cache_write: Option<f64>,
}

impl Usage {
    fn tokens(&self) -> Tokens {
        // The cast saturates, and a negative count becomes 0.
        let count = |count: Option<f64>| count.unwrap_or(0.0).round() as u64;
        Tokens {
            input: count(self.input),
            cache_read: count(self.cache_read),
            cache_write: count(self.cache_write),
            output: count(self.output),
        }
    }
}

fn named(model: Option<String>) -> Option<Arc<str>> {
    model.filter(|model| !model.is_empty()).map(Arc::from)
}

fn known(model: Option<Arc<str>>) -> Arc<str> {
    model.unwrap_or_else(|| Arc::from(UNKNOWN_MODEL))
}

impl State {
    pub(super) fn read_line(&mut self, text: &str, out: &mut Vec<Request>) {
        // Most lines are prompts and tool results: skip them before the parse.
        if !text.contains("\"usage\"") && !text.contains("\"model_change\"") {
            return;
        }
        let Ok(line) = serde_json::from_str::<Line>(text) else {
            return;
        };
        let (model, usage) = match (line.kind.as_str(), line.message) {
            ("model_change", _) => {
                if let Some(model) = named(line.model_id) {
                    self.model = Some(model);
                }
                return;
            }
            ("message", Some(message)) if message.role == "assistant" => {
                let model = named(message.response_model).or_else(|| named(message.model));
                if model.is_some() {
                    self.model.clone_from(&model);
                }
                (model, message.usage)
            }
            // Model calls a tool made. They need not be of the session's model.
            ("message", Some(message)) if message.role == "toolResult" => (None, message.usage),
            ("usage", _) => (named(line.model), line.usage),
            ("compaction" | "branch_summary", _) => (self.model.clone(), line.usage),
            _ => return,
        };
        let tokens = usage.map(|usage| usage.tokens()).unwrap_or_default();
        if tokens.is_zero() {
            return;
        }
        out.push(Request {
            key: line
                .id
                .filter(|id| !id.is_empty())
                .map(|id| hashed((id, line.timestamp))),
            at: line.timestamp,
            model: known(model),
            tokens,
        });
    }
}

/// The folder Pi keeps its sessions in on this host. Reads Pi's settings.
pub fn sessions_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var(name).ok();
    sessions_dir_from(
        crate::acp::quick_chat::home_dir().as_deref(),
        var("PI_CODING_AGENT_DIR").as_deref(),
        var("PI_CODING_AGENT_SESSION_DIR").as_deref(),
    )
}

/// `PI_CODING_AGENT_SESSION_DIR`, else the `sessionDir` setting, else
/// `sessions` in Pi's config folder, in the order Pi asks them.
fn sessions_dir_from(
    home: Option<&Path>,
    agent_dir: Option<&str>,
    session_dir: Option<&str>,
) -> Option<PathBuf> {
    let set = |dir: Option<&str>| dir.filter(|dir| !dir.is_empty()).map(str::to_string);
    let chosen = set(session_dir);
    let agent_dir = match set(agent_dir) {
        Some(dir) => Some(expand(&dir, home)),
        None => home.map(|home| home.join(".pi").join("agent")),
    };
    let chosen = chosen.or_else(|| agent_dir.as_deref().and_then(setting));
    if let Some(dir) = chosen.map(|dir| expand(&dir, home)) {
        if dir.is_absolute() {
            return Some(dir);
        }
        // Pi resolves it from the folder of each project.
        log::warn!("[token-usage] Pi's session folder is a relative path; reading the default");
    }
    Some(agent_dir?.join("sessions"))
}

/// `path` with a leading `~` as `home`, the way Pi expands it.
fn expand(path: &str, home: Option<&Path>) -> PathBuf {
    let Some(home) = home else {
        return PathBuf::from(path);
    };
    if path == "~" {
        return home.to_path_buf();
    }
    let rest = path
        .strip_prefix("~/")
        .or_else(|| path.strip_prefix("~\\").filter(|_| cfg!(windows)));
    match rest {
        // `join` would drop `home` for a rooted rest, as in `~//x`.
        Some(rest) => home.join(rest.trim_start_matches(std::path::is_separator)),
        None => PathBuf::from(path),
    }
}

/// The `sessionDir` of Pi's global settings. Empty settings are no settings.
fn setting(agent_dir: &Path) -> Option<String> {
    let text = match std::fs::read_to_string(agent_dir.join("settings.json")) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!(
                    "[token-usage] Pi's settings could not be read: {:?}",
                    error.kind()
                );
            }
            return None;
        }
    };
    if text.is_empty() {
        return None;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let Ok(settings) = serde_json::from_str::<serde_json::Value>(text) else {
        log::warn!("[token-usage] Pi's settings are not JSON; reading the default folder");
        return None;
    };
    settings
        .get("sessionDir")
        .and_then(serde_json::Value::as_str)
        .filter(|dir| !dir.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
#[path = "pi_tests.rs"]
mod tests;
