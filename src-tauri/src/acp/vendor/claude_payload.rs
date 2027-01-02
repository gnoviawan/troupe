//! Claude Agent ACP sends the bytes of a file up to three times: in
//! `_meta.claudeCode.toolResponse`, in `rawOutput` and in `content`. The
//! copies go when `content` carries them. Every other field stays, among them
//! those the host reads (`status`, `isAsync`, `outputFile`, usage counts).
//!
//! `toolResponse` comes in an update of its own, just before the result. Its
//! copies go at once for the tools whose result always carries them.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

/// On an image block: the client may keep it past its usual bound.
const KEEP_IMAGE: &str = "troupe/keepImage";
/// Shorter images fit the client's usual bound.
const LARGE_IMAGE: usize = 64 * 1024;
const MAX_TRACKED: usize = 1024;

/// Fields of an edit's `toolResponse` that hold file text.
const EDIT_FIELDS: [&str; 8] = [
    "content",
    "originalFile",
    "oldString",
    "newString",
    "structuredPatch",
    "gitDiff",
    "old_source",
    "new_source",
];

#[derive(Default, Clone, Copy)]
struct Shown {
    image: bool,
    diff: bool,
}

/// What the content of recent calls showed.
#[derive(Default)]
pub(super) struct Payloads {
    shown: HashMap<String, Shown>,
}

fn items(update: &Value) -> &[Value] {
    update
        .get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn block<'a>(item: &'a Value, kind: &str) -> Option<&'a Value> {
    let block = item.get("content")?;
    (item.get("type")?.as_str()? == "content" && block.get("type")?.as_str()? == kind)
        .then_some(block)
}

impl Payloads {
    /// Returns whether `update` changed.
    pub(super) fn trim(&mut self, update: &mut Value) -> bool {
        let Some(id) = update.get("toolCallId").and_then(Value::as_str) else {
            return false;
        };
        let id = id.to_string();
        let content = items(update);
        let now = Shown {
            image: content.iter().any(|item| block(item, "image").is_some()),
            diff: content
                .iter()
                .any(|item| item.get("type").and_then(Value::as_str) == Some("diff")),
        };
        let has_text = content.iter().any(|item| block(item, "text").is_some());
        let mut shown = self.shown.get(&id).copied().unwrap_or_default();
        if now.image || now.diff {
            shown.image |= now.image;
            shown.diff |= now.diff;
            if self.shown.len() >= MAX_TRACKED {
                self.shown.clear();
            }
            self.shown.insert(id.clone(), shown);
        }
        let tool = update
            .pointer("/_meta/claudeCode/toolName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let mut changed = false;
        if let Some(response) = update.pointer_mut("/_meta/claudeCode/toolResponse") {
            changed |= trim_response(&tool, response, shown);
        }
        if (now.image || has_text) && update.get("rawOutput").is_some() {
            changed |= trim_raw_output(&tool, update);
        }
        if now.image {
            changed |= mark_images(update);
        }
        if matches!(
            update.get("status").and_then(Value::as_str),
            Some("completed" | "failed")
        ) {
            self.shown.remove(&id);
        }
        changed
    }
}

fn remove(map: &mut Map<String, Value>, key: &str) -> bool {
    map.get(key).is_some_and(|value| !value.is_null()) && map.remove(key).is_some()
}

fn trim_response(tool: &str, response: &mut Value, shown: Shown) -> bool {
    let mut changed = false;
    if let Some(fields) = response.as_object_mut() {
        match tool {
            // The result of a Read shows the file: its text, its image, or
            // a line that names the document.
            "Read" => {
                let kind = fields
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if let Some(file) = fields.get_mut("file").and_then(Value::as_object_mut) {
                    changed |= remove(file, "base64");
                    if kind == "text" {
                        changed |= remove(file, "content");
                    }
                    if kind == "notebook" {
                        changed |= remove(file, "cells");
                    }
                }
                for page in fields
                    .get_mut("pages")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if let Some(page) = page.as_object_mut() {
                        changed |= remove(page, "base64");
                    }
                }
            }
            "Edit" | "MultiEdit" | "Write" | "NotebookEdit" if shown.diff => {
                for key in EDIT_FIELDS {
                    changed |= remove(fields, key);
                }
            }
            _ => {}
        }
    }
    // An MCP server's result is a list of blocks, which the content repeats.
    if tool.starts_with("mcp__") || shown.image {
        changed |= strip_image_bytes(response, 0);
    }
    changed
}

/// Remove the bytes of every image block inside `value`.
fn strip_image_bytes(value: &mut Value, depth: usize) -> bool {
    if depth > 6 {
        return false;
    }
    match value {
        Value::Array(list) => list
            .iter_mut()
            .fold(false, |any, item| strip_image_bytes(item, depth + 1) | any),
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("image") {
                let mut changed =
                    map.get("data").is_some_and(Value::is_string) && remove(map, "data");
                if let Some(source) = map.get_mut("source").and_then(Value::as_object_mut) {
                    changed |= remove(source, "data");
                }
                return changed;
            }
            map.values_mut()
                .fold(false, |any, item| strip_image_bytes(item, depth + 1) | any)
        }
        _ => false,
    }
}

fn trim_raw_output(tool: &str, update: &mut Value) -> bool {
    let content = items(update);
    let images: Vec<&str> = content
        .iter()
        .filter_map(|item| block(item, "image")?.get("data")?.as_str())
        .collect();
    let texts: Vec<&str> = content
        .iter()
        .filter_map(|item| block(item, "text")?.get("text")?.as_str())
        .collect();
    let Some(raw) = update.get("rawOutput") else {
        return false;
    };
    // Clients parse the raw text of other tools; a file's text is only shown.
    if let (Value::String(text), "Read") = (raw, tool) {
        let repeated = !text.is_empty() && texts.iter().any(|shown| !shown.trim().is_empty());
        if repeated {
            if let Some(map) = update.as_object_mut() {
                map.remove("rawOutput");
            }
        }
        return repeated;
    }
    let Value::Array(blocks) = raw else {
        return false;
    };
    let document = texts.iter().any(|shown| shown.starts_with("[document"));
    let repeated: Vec<bool> = blocks
        .iter()
        .map(|raw| {
            let data = raw.pointer("/source/data").and_then(Value::as_str);
            match (raw.get("type").and_then(Value::as_str), data) {
                (Some("image"), Some(data)) => images.contains(&data),
                (Some("document"), Some(_)) => document,
                _ => false,
            }
        })
        .collect();
    let Some(Value::Array(blocks)) = update.get_mut("rawOutput") else {
        return false;
    };
    let mut changed = false;
    for (raw, repeated) in blocks.iter_mut().zip(repeated) {
        if let (true, Some(source)) = (
            repeated,
            raw.get_mut("source").and_then(Value::as_object_mut),
        ) {
            changed |= remove(source, "data");
        }
    }
    changed
}

fn mark_images(update: &mut Value) -> bool {
    let mut changed = false;
    let list = update.get_mut("content").and_then(Value::as_array_mut);
    for item in list.into_iter().flatten() {
        let large = block(item, "image")
            .and_then(|block| block.get("data")?.as_str())
            .is_some_and(|data| data.len() > LARGE_IMAGE);
        if large {
            super::object(&mut item["content"], "_meta").insert(KEEP_IMAGE.into(), json!(true));
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
#[path = "claude_payload_tests.rs"]
mod tests;
