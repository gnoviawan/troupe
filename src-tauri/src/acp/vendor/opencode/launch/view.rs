//! How the host sees the modes of a session.

use serde_json::{json, Value};

use super::super::{list, ASK_MODE};
use super::config::{ASK_LABEL, HELPER_MODE, RUN_MODE};

/// What a session shows of its modes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum View {
    /// An ordinary chat. `asks`: Troupe's asking agent is in effect.
    Chat { asks: bool },
    /// Only the dedicated agent.
    Only,
    /// A helper: the modes of a chat, in the mode a chat starts in. A client
    /// keeps them as the agent's modes.
    Shown { asks: bool, mode: String },
}

fn id(entry: &Value) -> &str {
    entry["value"]
        .as_str()
        .or_else(|| entry["id"].as_str())
        .unwrap_or_default()
}

/// The modes a reply offers.
pub(super) fn offered(value: &Value) -> Vec<String> {
    let option = list(value, "configOptions")
        .iter()
        .find(|o| o["id"] == "mode");
    let entries = match option {
        Some(option) => list(option, "options"),
        None => list(&value["modes"], "availableModes"),
    };
    entries.iter().map(|e| id(e).to_string()).collect()
}

fn shape(entries: &mut Vec<Value>, view: &View) {
    match view {
        View::Only => entries.retain(|e| id(e) == RUN_MODE),
        View::Chat { asks } | View::Shown { asks, .. } => {
            entries.retain(|e| id(e) != HELPER_MODE && (*asks || id(e) != ASK_MODE));
            for entry in entries.iter_mut().filter(|e| id(e) == ASK_MODE) {
                entry["name"] = json!(ASK_LABEL);
            }
        }
    }
}

/// Rewrite the modes in a reply or an update.
pub(super) fn apply(value: &mut Value, view: &View) {
    let shown = match view {
        View::Shown { mode, .. } => Some(mode),
        _ => None,
    };
    if let Some(options) = value.get_mut("configOptions").and_then(Value::as_array_mut) {
        for option in options.iter_mut().filter(|o| o["id"] == "mode") {
            if let Some(entries) = option.get_mut("options").and_then(Value::as_array_mut) {
                shape(entries, view);
            }
            if let Some(mode) = shown {
                option["currentValue"] = json!(mode);
            }
        }
    }
    if let Some(modes) = value.get_mut("modes").filter(|m| m.is_object()) {
        if let Some(entries) = modes
            .get_mut("availableModes")
            .and_then(Value::as_array_mut)
        {
            shape(entries, view);
        }
        if let Some(mode) = shown {
            modes["currentModeId"] = json!(mode);
        }
    }
    if let (Some(mode), Some(current)) = (shown, value.get_mut("currentModeId")) {
        *current = json!(mode);
    }
}

/// The mode a request would switch to.
pub(super) fn switch_to<'a>(method: &str, params: &'a Value) -> Option<&'a str> {
    match method {
        "session/set_mode" => Some(params["modeId"].as_str().unwrap_or_default()),
        "session/set_config_option" if params["configId"] == "mode" => {
            Some(params["value"].as_str().unwrap_or_default())
        }
        _ => None,
    }
}

/// Make a prompt that starts with `/` plain text, so that OpenCode runs no
/// command for it.
pub(super) fn no_command(prompt: &mut Value) -> bool {
    let Some(blocks) = prompt.as_array_mut() else {
        return false;
    };
    for block in blocks.iter_mut() {
        let audience = list(&block["annotations"], "audience");
        let hidden = audience.len() == 1 && (audience[0] == "assistant" || audience[0] == "user");
        if hidden {
            continue;
        }
        if block["type"] == "resource" && block["resource"]["text"].is_string() {
            return false;
        }
        if block["type"] != "text" {
            continue;
        }
        let words = block["text"].as_str().unwrap_or_default();
        let start = words.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if start.is_empty() {
            continue;
        }
        if !start.starts_with('/') {
            return false;
        }
        // OpenCode trims white space, not this mark.
        block["text"] = json!(format!("\u{200b}{words}"));
        return true;
    }
    false
}
