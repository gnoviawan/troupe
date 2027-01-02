//! `agy acp` reports a call of an MCP tool as kind `execute`, titled
//! `MCP Tool <tool>`, with the tool's input wrapped in
//! `{ServerName, ToolName, Arguments}`. The host's tool policy would take that
//! for a shell command, and the clients would not know the tool. So such a
//! call becomes what other agents send: kind `other`, title
//! `mcp__<server>__<tool>` and the tool's own input.

use serde_json::{json, Map, Value};

/// The tool of `agy acp` that calls an MCP tool.
const CALL_MCP_TOOL: &str = "call_mcp_tool";
const TITLE_PREFIX: &str = "MCP Tool ";

/// The line with its MCP tool call in the usual shape. Any other line stays
/// as it is.
pub(super) fn with_named_mcp_call(line: String) -> String {
    // Cheap, so that the usual line is not parsed twice.
    if !line.contains(CALL_MCP_TOOL) && !line.contains("\"ServerName\"") {
        return line;
    }
    let Ok(mut frame) = serde_json::from_str::<Value>(&line) else {
        return line;
    };
    let at = match frame.get("method").and_then(Value::as_str) {
        Some("session/update") => "/params/update",
        Some("session/request_permission") => "/params/toolCall",
        _ => return line,
    };
    let Some(call) = frame.pointer_mut(at).and_then(Value::as_object_mut) else {
        return line;
    };
    if !name_mcp_call(call) {
        return line;
    }
    frame.to_string()
}

/// Whether `call` changed.
fn name_mcp_call(call: &mut Map<String, Value>) -> bool {
    let text = |key: &str| call.get(key).and_then(Value::as_str);
    let update = text("sessionUpdate");
    if update.is_some_and(|kind| !matches!(kind, "tool_call" | "tool_call_update")) {
        return false;
    }
    let announces = update == Some("tool_call");
    let named = match text("name") {
        Some(name) => name == CALL_MCP_TOOL,
        None => text("title").is_some_and(|title| title.starts_with(TITLE_PREFIX)),
    };
    if !named {
        return false;
    }
    let wrapped = ["rawInput", "args"]
        .into_iter()
        .filter_map(|key| call.get(key))
        .find_map(unwrap_call);
    match wrapped {
        Some((title, input)) => {
            call.insert("title".to_string(), Value::String(title));
            call.insert("rawInput".to_string(), input);
        }
        // A later update that leaves out what the call is keeps the earlier
        // title and input.
        None if !announces => {
            call.remove("title");
            call.remove("rawInput");
        }
        None => {}
    }
    call.insert("kind".to_string(), json!("other"));
    true
}

/// The title and the tool's own input of a wrapped call.
fn unwrap_call(wrapped: &Value) -> Option<(String, Value)> {
    let part = |key: &str| {
        wrapped
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|part| !part.is_empty())
    };
    let title = format!(
        "mcp__{}__{}",
        server_part(part("ServerName")?),
        tool_part(part("ToolName")?)
    );
    let input = match wrapped.get("Arguments") {
        None | Some(Value::Null) => json!({}),
        Some(Value::String(encoded)) => serde_json::from_str::<Value>(encoded)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| Value::String(encoded.clone())),
        Some(input) => input.clone(),
    };
    Some((title, input))
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// The server as `mcp__<server>__<tool>` carries it. Readers split at the
/// first `__` and take no line break, so only those change: the name stays
/// the one the server was given under wherever it can.
fn server_part(server: &str) -> String {
    let mut part: String = server
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while part.contains("__") {
        part = part.replace("__", "_");
    }
    if part.ends_with('_') {
        part.pop();
        part.push('-');
    }
    part
}

/// The tool as the clients read it: `[A-Za-z0-9_-]+`.
fn tool_part(tool: &str) -> String {
    tool.chars()
        .map(|c| if is_ident(c) { c } else { '_' })
        .collect()
}
