//! Codex's MCP tool calls and permission requests in the shapes the host and
//! the chat read.

use std::collections::{HashMap, VecDeque};

use serde_json::{json, Map, Value};

use super::super::{list, text, text_content, MAX_TRACKED_CALLS};

const MAX_SHOWN_CHARS: usize = 32_000;

/// What an earlier report said of an MCP call. Later reports and the
/// permission request leave most of it out.
#[derive(Default, Clone)]
struct Seen {
    title: Option<String>,
    input: Value,
}

/// The MCP calls in flight, by session and call id.
#[derive(Default)]
pub(super) struct Calls {
    seen: HashMap<(String, String), Seen>,
    order: VecDeque<(String, String)>,
}

fn flagged(value: &Value, flag: &str) -> bool {
    value["_meta"][flag] == Value::Bool(true)
}

/// `{server, tool, arguments}`.
fn envelope(input: &Value) -> Option<(&str, &str)> {
    let fields = input.as_object()?;
    (fields.len() == 3 && fields.contains_key("arguments"))
        .then(|| Some((text(input, "server")?, text(input, "tool")?)))
        .flatten()
}

/// `{result, error}`, the output only MCP calls have.
fn is_output(output: &Value) -> bool {
    output.as_object().is_some_and(|fields| {
        fields.len() == 2 && fields.contains_key("result") && fields.contains_key("error")
    })
}

impl Calls {
    fn key(session: &str, call: &Value) -> (String, String) {
        (
            session.to_string(),
            text(call, "toolCallId").unwrap_or_default().to_string(),
        )
    }

    /// Whether a `tool_call` or `tool_call_update` is about an MCP call.
    pub(super) fn is_mcp(&self, session: &str, call: &Value) -> bool {
        if flagged(call, "is_mcp_tool_call") {
            return true;
        }
        text(call, "sessionUpdate") == Some("tool_call_update")
            && (self.seen.contains_key(&Self::key(session, call))
                || envelope(&call["rawInput"]).is_some()
                || is_output(&call["rawOutput"]))
    }

    pub(super) fn asks_for_mcp(&self, params: &Value) -> bool {
        let session = text(params, "sessionId").unwrap_or_default();
        flagged(params, "is_mcp_tool_approval")
            || self
                .seen
                .contains_key(&Self::key(session, &params["toolCall"]))
    }

    /// Show an MCP call as the chat shows those of other agents.
    pub(super) fn update(&mut self, session: &str, call: &mut Value) {
        if text(call, "kind") == Some("execute") {
            call["kind"] = json!("other");
        }
        // Older adapters title a call `mcp.server.tool`, which no reader knows.
        if let Some((server, tool)) = envelope(&call["rawInput"]) {
            if text(call, "title") == Some(format!("mcp.{server}.{tool}").as_str()) {
                call["title"] = json!(format!("{server}: {tool}"));
            }
        }
        if list(call, "content").is_empty() {
            let content = output(&call["rawOutput"]);
            if !content.is_empty() {
                call["content"] = Value::Array(content);
            }
        }
        let key = Self::key(session, call);
        if matches!(text(call, "status"), Some("completed" | "failed")) {
            self.seen.remove(&key);
            return;
        }
        if !self.seen.contains_key(&key) {
            self.make_room();
            self.order.push_back(key.clone());
        }
        let seen = self.seen.entry(key).or_default();
        if let Some(title) = text(call, "title") {
            seen.title = Some(title.to_string());
        }
        if !call["rawInput"].is_null() {
            seen.input = call["rawInput"].clone();
        }
    }

    fn make_room(&mut self) {
        if self.order.len() >= MAX_TRACKED_CALLS {
            let seen = &self.seen;
            self.order.retain(|key| seen.contains_key(key));
        }
        while self.seen.len() >= MAX_TRACKED_CALLS {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.seen.remove(&oldest);
        }
    }

    pub(super) fn forget(&mut self, session: &str) {
        self.seen.retain(|(owner, _), _| owner != session);
        self.order.retain(|(owner, _)| owner != session);
    }

    /// Say in a permission request what it is about.
    pub(super) fn describe(&self, params: &mut Value, mcp: bool) {
        let session = text(params, "sessionId").unwrap_or_default().to_string();
        let Some(call) = params.get_mut("toolCall").filter(|call| call.is_object()) else {
            return;
        };
        let silent = list(call, "content").is_empty();
        if mcp {
            call["kind"] = json!("other");
            if let Some(seen) = self.seen.get(&Self::key(&session, call)) {
                if let (None, Some(title)) = (text(call, "title"), &seen.title) {
                    call["title"] = json!(title);
                }
                if call["rawInput"].is_null() && !seen.input.is_null() {
                    call["rawInput"] = seen.input.clone();
                }
            }
            if silent {
                if let Some(shown) = arguments(&call["rawInput"]["arguments"]) {
                    call["content"] = json!([bounded(&shown)]);
                }
            }
            log::debug!("[acp-vendor] described a codex MCP approval");
        } else if silent && text(call, "kind") == Some("edit") {
            let paths: Vec<&str> = list(call, "locations")
                .iter()
                .filter_map(|location| text(location, "path"))
                .collect();
            if !paths.is_empty() {
                call["content"] = json!([bounded(&paths.join("\n"))]);
            }
        }
    }
}

fn arguments(arguments: &Value) -> Option<String> {
    match arguments {
        Value::Null => None,
        Value::Object(fields) if fields.is_empty() => None,
        Value::Array(items) if items.is_empty() => None,
        Value::String(words) => (!words.trim().is_empty()).then(|| words.clone()),
        other => serde_json::to_string_pretty(other).ok(),
    }
}

fn bounded(words: &str) -> Value {
    match words.char_indices().nth(MAX_SHOWN_CHARS) {
        Some((cut, _)) => text_content(&format!("{}\n…", &words[..cut])),
        None => text_content(words),
    }
}

fn output(raw: &Value) -> Vec<Value> {
    let result = &raw["result"];
    let mut content: Vec<Value> = list(result, "content").iter().filter_map(block).collect();
    if content.is_empty() {
        if let Some(shown) = arguments(&result["structuredContent"]) {
            content.push(bounded(&shown));
        }
    }
    if let Some(error) = text(&raw["error"], "message") {
        content.push(bounded(error));
    }
    content
}

/// The fields of `from` that hold a string.
fn strings(from: &Value, required: &[&str], optional: &[&str]) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    for key in required {
        out.insert((*key).to_string(), json!(from.get(*key)?.as_str()?));
    }
    for key in optional {
        if let Some(value) = from.get(*key).and_then(Value::as_str) {
            out.insert((*key).to_string(), json!(value));
        }
    }
    Some(out)
}

/// One block of an MCP result as ACP tool call content.
fn block(item: &Value) -> Option<Value> {
    let kind = text(item, "type")?;
    let mut block = match kind {
        "text" => return text(item, "text").map(bounded),
        "image" | "audio" => strings(item, &["data", "mimeType"], &[])?,
        "resource_link" => {
            let mut link = strings(
                item,
                &["uri", "name"],
                &["mimeType", "title", "description"],
            )?;
            if let Some(size) = item["size"].as_i64() {
                link.insert("size".into(), json!(size));
            }
            link
        }
        "resource" => {
            let resource = &item["resource"];
            let inner = strings(resource, &["uri", "text"], &["mimeType"])
                .or_else(|| strings(resource, &["uri", "blob"], &["mimeType"]))?;
            Map::from_iter([("resource".to_string(), Value::Object(inner))])
        }
        _ => return None,
    };
    block.insert("type".into(), json!(kind));
    Some(json!({ "type": "content", "content": block }))
}

#[cfg(test)]
#[path = "codex_tools_tests.rs"]
mod tests;
