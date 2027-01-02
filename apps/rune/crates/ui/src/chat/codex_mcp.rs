//! Codex wraps the input of an MCP tool call as `{server, tool, arguments}`.

use serde_json::Value;

/// The tool's own arguments when `input` is Codex's wrapper, else `input`.
pub(super) fn arguments(input: &Value) -> &Value {
    let Some(fields) = input.as_object() else { return input };
    let named = |key: &str| fields.get(key).is_some_and(Value::is_string);
    match fields.get("arguments") {
        Some(inner) if fields.len() == 3 && named("server") && named("tool") => inner,
        _ => input,
    }
}

#[cfg(test)]
#[path = "codex_mcp_tests.rs"]
mod tests;
