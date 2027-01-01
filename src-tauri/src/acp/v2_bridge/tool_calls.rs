//! Tool calls. v2 patches one record by id: a field left out stays, null
//! clears it, chunks add to its content. v1 announces a tool call, then
//! updates it, and has no way to clear most fields.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::{diff, Object};

#[derive(Debug, Default)]
pub(super) struct ToolCalls(HashMap<String, ToolCall>);

#[derive(Debug, Default)]
struct ToolCall {
    name: Option<String>,
    /// As v1. Chunks need it: v1 sends the whole list each time.
    content: Vec<Value>,
    is_over: bool,
}

impl ToolCalls {
    /// A `tool_call_update` as the v1 update of the same tool call.
    pub(super) fn patch(&mut self, patch: Object, is_claude: bool) -> Option<Object> {
        let id = patch.get("toolCallId")?.as_str()?.to_owned();
        let mut update = fields_to_v1(patch);
        let is_new = !self.0.contains_key(&id);
        let call = self.0.entry(id).or_default();
        if let Some(Value::Array(content)) = update.get("content") {
            call.content.clone_from(content);
        }
        if let Some(status) = update.get("status").and_then(Value::as_str) {
            call.is_over = matches!(status, "completed" | "failed");
        }
        if let Some(name) = update.get("name").and_then(Value::as_str) {
            call.name = Some(name.to_owned());
        }
        if let (true, Some(name)) = (is_claude, &call.name) {
            note_claude_tool(&mut update, name);
        }
        let kind = if is_new {
            // v1 needs a title here; v2 only asks for one.
            let title = call.name.clone().unwrap_or_else(|| "Tool call".to_owned());
            update.entry("title").or_insert(Value::String(title));
            "tool_call"
        } else {
            "tool_call_update"
        };
        update.insert("sessionUpdate".to_owned(), json!(kind));
        Some(update)
    }

    /// A `tool_call_content_chunk`.
    pub(super) fn append(&mut self, chunk: &Object) -> Option<Object> {
        let id = chunk.get("toolCallId")?.as_str()?;
        let added = content_to_v1(chunk.get("content")?);
        if added.is_empty() {
            return None;
        }
        let mut content = self
            .0
            .get(id)
            .map(|call| call.content.clone())
            .unwrap_or_default();
        content.extend(added);
        let mut patch = Object::new();
        patch.insert("toolCallId".to_owned(), json!(id));
        // Back through `patch`, as content it has seen already.
        let mut update = self.patch(patch, false)?;
        self.0.get_mut(id)?.content.clone_from(&content);
        update.insert("content".to_owned(), Value::Array(content));
        Some(update)
    }

    /// The work stopped: no chunk comes for a tool call that is over.
    pub(super) fn rest(&mut self) {
        for call in self.0.values_mut().filter(|call| call.is_over) {
            call.content = Vec::new();
        }
    }
}

/// The host and the clients know Claude's tools by this key, which the v2
/// adapter left out for `name`.
fn note_claude_tool(update: &mut Object, name: &str) {
    let meta = update.entry("_meta").or_insert_with(|| json!({}));
    let claude = meta
        .as_object_mut()
        .map(|meta| meta.entry("claudeCode").or_insert_with(|| json!({})));
    if let Some(claude) = claude.and_then(Value::as_object_mut) {
        claude
            .entry("toolName")
            .or_insert_with(|| Value::String(name.to_owned()));
    }
}

/// The fields of a v2 tool call patch as v1 reads them. v1 takes null for
/// "unchanged", so a cleared field is sent empty, or not at all.
fn fields_to_v1(mut patch: Object) -> Object {
    patch.remove("capabilities");
    for list in ["content", "locations"] {
        if patch.get(list).is_some_and(Value::is_null) {
            patch.insert(list.to_owned(), json!([]));
        }
    }
    if patch.get("status").is_some_and(Value::is_null) {
        patch.insert("status".to_owned(), json!("pending"));
    }
    if patch.get("kind").is_some_and(|kind| !is_known_kind(kind)) {
        patch.insert("kind".to_owned(), json!("other"));
    }
    patch.retain(|_, value| !value.is_null());
    if let Some(status) = patch.get("status").and_then(Value::as_str) {
        let known = match status {
            "pending" | "in_progress" | "completed" | "failed" => status,
            "cancelled" => "failed",
            "paused" => "pending",
            _ => "in_progress",
        };
        let known = json!(known);
        patch.insert("status".to_owned(), known);
    }
    if let Some(Value::Array(content)) = patch.get("content") {
        let content = content.iter().flat_map(content_to_v1).collect();
        patch.insert("content".to_owned(), content);
    }
    patch
}

fn is_known_kind(kind: &Value) -> bool {
    matches!(
        kind.as_str(),
        Some(
            "read"
                | "edit"
                | "delete"
                | "move"
                | "search"
                | "execute"
                | "think"
                | "fetch"
                | "switch_mode"
                | "other"
        )
    )
}

fn content_to_v1(item: &Value) -> Vec<Value> {
    match item["type"].as_str() {
        Some("content") if is_known_block(&item["content"]) => vec![item.clone()],
        Some("diff") => diff::to_v1(item),
        Some("terminal") => vec![item.clone()],
        other => {
            log::debug!("[acp-v2] tool call content of type {other:?} dropped");
            Vec::new()
        }
    }
}

/// Whether v1 has this content block.
pub(super) fn is_known_block(block: &Value) -> bool {
    matches!(
        block["type"].as_str(),
        Some("text" | "image" | "audio" | "resource_link" | "resource")
    )
}

/// `session/request_permission` params. v1 shows the tool call and has no
/// place for the v2 title and description, so they go where it has none.
pub(super) fn permission_to_v1(mut params: Value, is_claude: bool) -> Value {
    let Some(params_of) = params.as_object_mut() else {
        return params;
    };
    let title = params_of.remove("title");
    let description = params_of.remove("description");
    let subject = params_of.remove("subject").unwrap_or_default();
    let mut call = match (subject["type"].as_str(), &subject["toolCall"]) {
        (Some("tool_call"), Value::Object(call)) => {
            let mut call = call.clone();
            // The host allows "other" by itself in places. It must not stand for
            // a kind the agent did not say, or v1 does not know.
            call.retain(|field, kind| field != "kind" || is_known_kind(kind));
            fields_to_v1(call)
        }
        (Some("command"), _) => command_call(&subject),
        _ => Object::new(),
    };
    if is_claude {
        if let Some(name) = call.get("name").and_then(Value::as_str).map(str::to_owned) {
            note_claude_tool(&mut call, &name);
        }
    }
    call.entry("toolCallId").or_insert(json!("permission"));
    call.entry("status").or_insert(json!("pending"));
    if !call.contains_key("title") {
        call.insert("title".to_owned(), title.unwrap_or_default());
        if let Some(text) = description.as_ref().and_then(Value::as_str) {
            let block = json!({ "type": "content", "content": { "type": "text", "text": text } });
            call.entry("content").or_insert_with(|| json!([block]));
        }
    }
    params_of.insert("toolCall".to_owned(), Value::Object(call));
    params
}

/// A `command` subject as the tool call that will run it.
fn command_call(subject: &Value) -> Object {
    let mut call = Object::new();
    if let Some(id) = subject["toolCallId"].as_str() {
        call.insert("toolCallId".to_owned(), json!(id));
    }
    call.insert("title".to_owned(), subject["command"].clone());
    call.insert("kind".to_owned(), json!("execute"));
    call.insert(
        "rawInput".to_owned(),
        json!({ "command": subject["command"], "cwd": subject["cwd"] }),
    );
    call
}
