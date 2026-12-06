//! The Add Custom ACP Agent dialog's import rules (`CustomAcpAgentDialog.tsx`): paste one
//! `AgentConfig` JSON, flat or in a Zed `agent_servers`/`acp.agents`/`agents` map, reject
//! unknown fields and raw secrets, and normalize the shape before the app persists it.
//!
//! The SVG itself is sanitized in `ui::agent_icon`; this module enforces the dialog's 64 KB
//! ingress cap and every JSON rule so they are testable without a renderer.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// Max icon SVG string size (64KB) — matches the picker upload cap.
pub const MAX_ICON_BYTES: usize = 64 * 1024;

const ARBITRARY_COMMAND_PROMPT: &str =
    "This will execute an arbitrary command on your machine. Are you sure you want to persist this agent?";
const ARBITRARY_COMMAND_TERMINAL_PROMPT: &str =
    "This agent requests the ACP terminal capability, which allows it to execute arbitrary commands on your machine. Are you sure you want to allow this?";

/// The confirmation text of one step.
#[must_use]
pub fn confirm_prompt(terminal: bool) -> &'static str {
    if terminal { ARBITRARY_COMMAND_TERMINAL_PROMPT } else { ARBITRARY_COMMAND_PROMPT }
}

/// A pasted config after validation. `icon` is still its pasted text; the app sanitizes it.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedAgent {
    pub config_id: Option<String>,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub allow_terminal: bool,
    pub icon: Option<String>,
}

impl ParsedAgent {
    /// The stored `acp/agents` record (`StoredAgentConfig` without `templateId`).
    #[must_use]
    pub fn save_value(&self, id: &str, config_id: &str, icon: Option<&str>) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), json!(id));
        out.insert("configId".into(), json!(config_id));
        out.insert("name".into(), json!(self.name));
        out.insert("command".into(), json!(self.command));
        out.insert("args".into(), json!(self.args));
        out.insert("env".into(), json!(self.env));
        out.insert("allowTerminal".into(), json!(self.allow_terminal));
        if let Some(icon) = icon.filter(|icon| !icon.is_empty()) {
            out.insert("icon".into(), json!(icon));
        }
        Value::Object(out)
    }
}

/// `looksLikeSecretValue`: a `$VAR` placeholder is safe; any other non-trivial value is not.
#[must_use]
pub fn looks_like_secret_value(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    let placeholder = value.strip_prefix('$').is_some_and(|rest| {
        let mut chars = rest.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    });
    !placeholder && value.len() >= 12
}

fn object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

/// One entry of a Zed agent map: its key becomes the config's name.
fn single_entry(inner: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    if inner.is_empty() {
        return Err("The agent map is empty.".into());
    }
    if inner.len() > 1 {
        return Err(format!("Found {} agent entries; paste one at a time.", inner.len()));
    }
    let (name, entry) = inner.iter().next().expect("one entry");
    let Some(entry) = object(entry) else {
        return Err(format!("Agent entry \"{name}\" must be a JSON object."));
    };
    let mut out = entry.clone();
    out.insert("name".into(), json!(name));
    Ok(out)
}

/// Unwrap a Zed-style map wrapper, or return the bare object unchanged.
fn unwrap_map_wrapper(obj: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    if let Some(inner) = obj.get("acp.agents").and_then(object) {
        return single_entry(inner);
    }
    if let Some(acp) = obj.get("acp").and_then(object)
        && let Some(inner) = acp.get("agents").and_then(object)
    {
        return single_entry(inner);
    }
    for key in ["agent_servers", "agents"] {
        if let Some(inner) = obj.get(key).and_then(object) {
            return single_entry(inner);
        }
    }
    Ok(obj.clone())
}

fn type_error(obj: &Map<String, Value>) -> Option<&'static str> {
    if obj.get("configId").is_some_and(|v| !v.is_string()) {
        return Some("configId must be a string.");
    }
    match obj.get("args") {
        Some(v) if !v.is_array() => return Some("args must be an array."),
        Some(Value::Array(list)) if list.iter().any(|v| !v.is_string()) => return Some("args must be an array of strings."),
        _ => {}
    }
    match obj.get("env") {
        Some(v) if !v.is_object() => return Some("env must be an object."),
        Some(Value::Object(env)) if env.values().any(|v| !v.is_string()) => return Some("env values must be strings."),
        _ => {}
    }
    if obj.get("allowTerminal").is_some_and(|v| !v.is_boolean()) {
        return Some("allowTerminal must be a boolean.");
    }
    if obj.get("icon").is_some_and(|v| !v.is_string()) {
        return Some("icon must be a string.");
    }
    None
}

/// Parse and validate the pasted JSON. The error text is the React dialog's where serde and
/// `JSON.parse` do not differ in kind; unknown fields and shape errors are exact.
pub fn parse_pasted_agent_config(raw: &str) -> Result<ParsedAgent, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Paste an agent config JSON first.".into());
    }
    let json: Value = serde_json::from_str(trimmed).map_err(|e| format!("Invalid JSON: {e}"))?;
    let Some(obj) = object(&json) else {
        return Err("Agent config must be a JSON object.".into());
    };
    let unwrapped = unwrap_map_wrapper(obj)?;
    if matches!(unwrapped.get("type").and_then(Value::as_str), Some("registry" | "extension")) {
        return Err("registry/extension agent entries are not supported in the custom-agent dialog; use the registry install flow.".into());
    }
    let dropped = ["type", "default_mode", "default_config_options", "favorite_config_option_values"];
    let allowed = ["configId", "name", "command", "args", "env", "allowTerminal", "icon"];
    let mut obj = Map::new();
    for (key, value) in &unwrapped {
        if dropped.contains(&key.as_str()) {
            continue;
        }
        if !allowed.contains(&key.as_str()) {
            return Err(format!(
                "Unknown field \"{key}\". Only configId, name, command, args, env, allowTerminal, icon are allowed."
            ));
        }
        obj.insert(key.clone(), value.clone());
    }
    let raw_config_id = obj.get("configId").and_then(Value::as_str);
    if obj.contains_key("configId") && raw_config_id.is_none() {
        return Err("configId must be a string.".into());
    }
    if raw_config_id.is_some_and(|id| id.trim().is_empty()) {
        return Err("configId cannot be empty or whitespace.".into());
    }
    if let Some(error) = type_error(&obj) {
        return Err(error.into());
    }
    if obj.get("icon").and_then(Value::as_str).is_some_and(|icon| icon.len() > MAX_ICON_BYTES) {
        return Err("icon is too large (max 64KB).".into());
    }
    let args = obj
        .get("args")
        .and_then(Value::as_array)
        .map(|args| args.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let env = obj
        .get("env")
        .and_then(Value::as_object)
        .map(|env| env.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect())
        .unwrap_or_default();
    let parsed = ParsedAgent {
        config_id: raw_config_id.map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned),
        name: obj.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        command: obj.get("command").and_then(Value::as_str).unwrap_or_default().to_owned(),
        args,
        env,
        allow_terminal: obj.get("allowTerminal").and_then(Value::as_bool).unwrap_or(false),
        icon: obj.get("icon").and_then(Value::as_str).map(str::to_owned),
    };
    let mut errors = Vec::new();
    if parsed.name.trim().is_empty() {
        errors.push("Name is required.");
    }
    if parsed.command.trim().is_empty() {
        errors.push("Command is required.");
    }
    if !errors.is_empty() {
        return Err(errors.join(" "));
    }
    for (key, value) in &parsed.env {
        if looks_like_secret_value(value) {
            return Err(format!(
                "refusing to persist a raw secret for env \"{key}\" on agent \"{}\"; store it in secure storage and reference it as ${key}",
                parsed.name
            ));
        }
    }
    Ok(parsed)
}

#[cfg(test)]
#[path = "custom_agents_tests.rs"]
mod tests;
