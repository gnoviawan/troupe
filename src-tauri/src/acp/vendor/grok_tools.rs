//! Grok's tool calls in the shapes the chat reads.

use std::path::Path;

use serde_json::{json, Value};

use super::{list, shared, text, text_content};

const MAX_SHOWN_CHARS: usize = 32_000;

/// The kind of Grok tool a call is (`task`, `use_tool`, `execute`).
pub(super) fn kind(call: &Value) -> Option<&str> {
    text(&call["_meta"]["x.ai/tool"], "kind")
}

/// `server__tool` as `mcp__server__tool`, with the tool's own input.
pub(super) fn name_mcp(call: &mut Value) {
    let input = call.get("rawInput").cloned().unwrap_or_default();
    let wrapped = kind(call) == Some("use_tool")
        || text(&input, "variant") == Some("UseTool")
        || text(call, "title") == Some("use_tool");
    if !wrapped {
        return;
    }
    let Some(name) = text(&input, "tool_name") else {
        return;
    };
    let Some((server, tool)) = name.split_once("__") else {
        return;
    };
    if server.is_empty() || tool.is_empty() {
        return;
    }
    call["title"] = json!(format!("mcp__{server}__{tool}"));
    let mut inner = input
        .get("tool_input")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if let Some(encoded) = inner.as_str() {
        if let Ok(decoded) = serde_json::from_str::<Value>(encoded) {
            inner = decoded;
        }
    }
    call["rawInput"] = inner;
}

fn bounded(text: &str) -> Value {
    match text.char_indices().nth(MAX_SHOWN_CHARS) {
        Some((cut, _)) => text_content(&format!("{}\n…", &text[..cut])),
        None => text_content(text),
    }
}

/// The readable text of a `rawOutput` such as
/// `{type: "ListDir", Content: {content: "..."}}`.
fn readable(output: &Value) -> Option<&str> {
    const KEYS: [&str; 7] = [
        "output_for_prompt",
        "tool_output_for_prompt",
        "content",
        "message",
        "output",
        "summary",
        "result",
    ];
    let direct = |value: &'_ Value| KEYS.iter().any(|key| text(value, key).is_some());
    if direct(output) {
        return KEYS.iter().find_map(|key| text(output, key));
    }
    let (_, inner) = output
        .as_object()?
        .iter()
        .find(|(key, _)| key.starts_with(|c: char| c.is_ascii_uppercase()))?;
    match inner {
        Value::String(inner) => Some(inner.as_str()).filter(|s| !s.trim().is_empty()),
        _ => KEYS.iter().find_map(|key| text(inner, key)),
    }
}

pub(super) fn show_output(call: &mut Value, cwd: &Path) {
    let Some(output) = call.get("rawOutput").filter(|o| o.is_object()) else {
        return;
    };
    let kind = text(output, "type").unwrap_or_default();
    let has_content = !list(call, "content").is_empty();
    let mut failed = false;
    let shown = match kind {
        "MCP" => {
            let result = &output["output"];
            failed = text(result, "Error").is_some() || output["is_error"] == json!(true);
            text(result, "OkayOutput")
                .or_else(|| text(result, "Error"))
                .filter(|_| !has_content)
                .map(bounded)
        }
        // Media that went to an upload address is not kept here on purpose.
        "ImageGen" | "ImageEdit" | "ImageToVideo" | "ReferenceToVideo" => {
            text(output, "path").and_then(|path| shared::media(cwd, path))
        }
        "Text" | "Todo" | "SubagentCompleted" => None,
        _ if has_content => None,
        _ if !matches!(text(call, "status"), Some("completed" | "failed")) => None,
        _ => readable(output).map(bounded),
    };
    // The bytes of a command's output repeat its text.
    if kind == "Bash" {
        if let Some(output) = call["rawOutput"].as_object_mut() {
            output.remove("output");
        }
    }
    if failed {
        call["status"] = json!("failed");
    }
    if let Some(shown) = shown {
        call["content"] = json!([shown]);
    }
}
