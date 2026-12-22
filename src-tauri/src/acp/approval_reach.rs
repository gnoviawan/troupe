//! How far a session mode or an approval option lets an agent act without
//! asking the user. A device that may not approve may not raise it.
//!
//! The levels follow the mode menus of the clients. A mode this table does
//! not know counts as asking: agents name their own modes, and most of them
//! say nothing about approvals.

use std::collections::BTreeMap;

use serde_json::Value;

use super::session_payload::SessionControls;

/// Every action the agent would ask about still asks.
pub const ASKS: u8 = 0;
/// Some actions, such as edits, run without asking.
const PARTLY: u8 = 1;
/// The agent asks about nothing.
const NEVER_ASKS: u8 = 2;

/// Lowercase, without a URL-style prefix, `-`, `_` and spaces.
fn normalized(id: &str) -> String {
    id.rsplit('#')
        .next()
        .unwrap_or(id)
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The reach of a mode id, or of the value of an approval option.
#[must_use]
pub fn mode_reach(id: &str) -> u8 {
    match normalized(id).as_str() {
        "acceptedits" | "autoedit" | "auto" | "agent" | "workspacewrite" | "onfailure" => PARTLY,
        "bypasspermissions" | "agentfullaccess" | "fullaccess" | "dangerfullaccess" | "yolo"
        | "autopilot" | "never" | "true" => NEVER_ASKS,
        _ => ASKS,
    }
}

/// [`mode_reach`] of a config option's value, a string or a boolean.
#[must_use]
pub fn value_reach(value: &Value) -> u8 {
    match value {
        Value::Bool(true) => NEVER_ASKS,
        Value::String(text) => mode_reach(text),
        _ => ASKS,
    }
}

/// Whether a config option of this id decides when the agent asks.
#[must_use]
pub fn is_approval_option(id: &str) -> bool {
    let id = normalized(id);
    id == "mode" || ["permission", "approval", "sandbox"].iter().any(|word| id.contains(word))
}

/// The reach of a stored start setup: a mode and config options.
#[must_use]
pub fn setup_reach(mode: Option<&str>, options: &BTreeMap<String, String>) -> u8 {
    options
        .iter()
        .filter(|(id, _)| is_approval_option(id))
        .map(|(_, value)| mode_reach(value))
        .chain(mode.map(mode_reach))
        .max()
        .unwrap_or(ASKS)
}

fn is_mode_option(option: &Value) -> bool {
    option["id"] == "mode" || option["category"] == "mode"
}

fn options(controls: Option<&SessionControls>) -> &[Value] {
    controls
        .and_then(|controls| controls.config_options.as_ref())
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The reach of the mode a session runs in now. An agent may report its mode
/// both as a mode and as an option; the stricter report counts. A session
/// without a record asks.
#[must_use]
pub fn current_mode_reach(controls: Option<&SessionControls>) -> u8 {
    let mode = controls
        .and_then(|controls| controls.modes.as_ref())
        .and_then(|modes| modes["currentModeId"].as_str())
        .map(mode_reach);
    let option = options(controls)
        .iter()
        .find(|option| is_mode_option(option))
        .map(|option| value_reach(&option["currentValue"]));
    mode.into_iter().chain(option).min().unwrap_or(ASKS)
}

/// Whether setting the config option `id` to `value` lets the session ask
/// less than it does now.
#[must_use]
pub fn option_asks_less(controls: Option<&SessionControls>, id: &str, value: &Value) -> bool {
    let stored = options(controls).iter().find(|option| option["id"] == id);
    let mode = normalized(id) == "mode" || stored.is_some_and(is_mode_option);
    if !mode && !is_approval_option(id) {
        return false;
    }
    let now = if mode {
        current_mode_reach(controls)
    } else {
        stored.map_or(ASKS, |option| value_reach(&option["currentValue"]))
    };
    value_reach(value) > now
}

#[cfg(test)]
#[path = "approval_reach_tests.rs"]
mod tests;
