//! OpenCode sub-agent profiles. OpenCode's own modes do not ask before they act, so the host
//! starts a run set to "Ask in chat" in [`ASK_MODE`] unless the profile names another mode.

use serde_json::{Value, json};

use super::subagents::{Object, skips_prompts, with_saved_mode};
use crate::acp::opencode::ASK_MODE;

/// What the open row says of a profile that runs without asking.
pub const WARNING: &str = "OpenCode does not ask in this mode. Runs act without approval. Choose Ask first to approve actions in chat.";

fn str_of<'a>(p: &'a Object, key: &str) -> &'a str {
    p.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn allows_all(p: &Object) -> bool {
    str_of(p, "approvals") == "allowAll"
}

/// The mode chosen for the profile, as the host reads it.
#[must_use]
pub fn chosen(p: &Object) -> Option<&str> {
    let option = p.get("configOptions").and_then(|o| o.get("mode")).and_then(Value::as_str);
    option.or_else(|| p.get("mode").and_then(Value::as_str)).filter(|m| !m.is_empty())
}

/// Whether an OpenCode profile set to ask has a chosen mode that does not ask.
#[must_use]
pub fn unasked(p: &Object) -> bool {
    !allows_all(p) && chosen(p).is_some_and(|m| m != ASK_MODE)
}

/// [`skips_prompts`], also for the modes of OpenCode.
#[must_use]
pub fn skips(p: &Object, opencode: bool) -> bool {
    skips_prompts(p) || (opencode && unasked(p))
}

/// The modes in the `mode` config option. OpenCode 2.6 sends only that.
#[must_use]
pub fn modes_of(options: &[Value]) -> Option<Value> {
    let option = options.iter().find(|o| o["id"] == "mode")?;
    let list: Vec<Value> = option["options"]
        .as_array()?
        .iter()
        .filter_map(|o| {
            let id = o["value"].as_str()?;
            let mut mode = json!({ "id": id, "name": o["name"].as_str().unwrap_or(id) });
            if let Some(about) = o["description"].as_str() {
                mode["description"] = json!(about);
            }
            Some(mode)
        })
        .collect();
    (!list.is_empty()).then(|| json!({ "currentModeId": option["currentValue"], "availableModes": list }))
}

/// [`with_saved_mode`] for an OpenCode profile: with no mode chosen, the one its runs get.
#[must_use]
pub fn shown(p: &Object, modes: Option<&Value>) -> Option<Value> {
    let offered = modes.and_then(|m| m["availableModes"].as_array()).is_some_and(|l| l.iter().any(|m| m["id"] == ASK_MODE));
    let current = chosen(p).or((offered && !allows_all(p)).then_some(ASK_MODE));
    let mut view = with_saved_mode(modes, current)?;
    for mode in view["availableModes"].as_array_mut().into_iter().flatten() {
        if mode["id"] == ASK_MODE && mode["name"] == ASK_MODE {
            mode["name"] = json!("Ask first");
        }
    }
    Some(view)
}

/// The change that saves `mode`. An older pick kept as a config option would win over it.
#[must_use]
pub fn pick(p: &Object, mode: &str) -> Vec<(&'static str, Value)> {
    let mut change = vec![("mode", json!(mode))];
    if let Some(options) = p.get("configOptions").and_then(Value::as_object).filter(|o| o.contains_key("mode")) {
        let mut rest = options.clone();
        rest.remove("mode");
        change.push(("configOptions", Value::Object(rest)));
    }
    change
}

#[cfg(test)]
#[path = "subagents_opencode_tests.rs"]
mod tests;
