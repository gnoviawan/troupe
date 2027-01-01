//! Messages, plans and usage, v2 to v1.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::tool_calls::is_known_block;
use super::Object;

/// What the host got of each message, by kind and id. v1 can only add to a
/// message, and v2 may send a whole one after its chunks.
#[derive(Debug, Default)]
pub(super) struct Messages {
    current: HashMap<Key, Shown>,
    /// Those of the work before. The agent may still send one whole.
    last: HashMap<Key, Shown>,
}

type Key = (String, String);

#[derive(Debug, Default)]
struct Shown {
    text: String,
    /// How many blocks without text, such as images.
    others: usize,
}

impl Messages {
    /// The work stopped.
    pub(super) fn rest(&mut self) {
        if !self.current.is_empty() {
            self.last = std::mem::take(&mut self.current);
        }
    }

    pub(super) fn chunk(&mut self, kind: &str, update: Object) -> Option<Value> {
        let content = update.get("content")?;
        if !is_known_block(content) {
            log::debug!("[acp-v2] {kind} with unknown content dropped");
            return None;
        }
        let message = kind.trim_end_matches("_chunk");
        let key = key(message, &update);
        let before = self.last.remove(&key);
        let shown = self
            .current
            .entry(key)
            .or_insert(before.unwrap_or_default());
        match content["text"].as_str() {
            Some(text) => shown.text.push_str(text),
            None => shown.others += 1,
        }
        Some(Value::Object(update))
    }

    pub(super) fn whole(&mut self, kind: &str, update: &Object) -> Vec<Value> {
        let blocks = update.get("content").and_then(Value::as_array);
        let blocks: Vec<&Value> = blocks
            .into_iter()
            .flatten()
            .filter(|block| is_known_block(block))
            .collect();
        if blocks.is_empty() {
            return Vec::new();
        }
        let key = key(kind, update);
        let shown = self.current.get(&key).or_else(|| self.last.get(&key));
        let blocks: Vec<Value> = match shown {
            None => blocks.into_iter().cloned().collect(),
            Some(shown) => {
                let text: String = blocks
                    .iter()
                    .filter_map(|block| block["text"].as_str())
                    .collect();
                let rest = text.strip_prefix(shown.text.as_str());
                if rest.is_none() {
                    log::debug!("[acp-v2] {kind} that replaces shown text dropped");
                }
                let rest = rest.filter(|rest| !rest.is_empty());
                let others = blocks.into_iter().filter(|block| block["text"].is_null());
                rest.map(|rest| json!({ "type": "text", "text": rest }))
                    .into_iter()
                    .chain(others.skip(shown.others).cloned())
                    .collect()
            }
        };
        blocks
            .into_iter()
            .filter_map(|block| {
                let mut chunk = update.clone();
                chunk.insert("sessionUpdate".to_owned(), json!(format!("{kind}_chunk")));
                chunk.insert("content".to_owned(), block);
                chunk.retain(|_, value| !value.is_null());
                self.chunk(&format!("{kind}_chunk"), chunk)
            })
            .collect()
    }
}

fn key(kind: &str, update: &Object) -> Key {
    let id = update.get("messageId").and_then(Value::as_str);
    (kind.to_owned(), id.unwrap_or_default().to_owned())
}

/// `usage_update`. v1 needs both numbers each time; v2 leaves out what did not
/// change and sends null for a number it no longer knows.
pub(super) fn usage(known: &mut Object, update: Object) -> Option<Value> {
    for field in ["used", "size", "cost"] {
        match update.get(field) {
            Some(Value::Null) => {
                known.remove(field);
            }
            Some(value) => {
                known.insert(field.to_owned(), value.clone());
            }
            None => {}
        }
    }
    if !known.contains_key("used") || !known.contains_key("size") {
        return None;
    }
    let mut update = update;
    update.extend(known.clone());
    update.retain(|_, value| !value.is_null());
    Some(Value::Object(update))
}

/// `plan_update` as the one checklist v1 has. A Markdown plan has no v1 form.
pub(super) fn plan(plan: &Value) -> Option<Value> {
    if plan["type"] != "items" {
        log::debug!("[acp-v2] plan of type {} dropped", plan["type"]);
        return None;
    }
    let entries: Vec<Value> = plan["entries"]
        .as_array()?
        .iter()
        .filter(|entry| entry.is_object() && entry["status"] != "cancelled")
        .map(|entry| {
            let mut entry = entry.clone();
            if !matches!(entry["priority"].as_str(), Some("high" | "medium" | "low")) {
                entry["priority"] = json!("medium");
            }
            if !matches!(
                entry["status"].as_str(),
                Some("pending" | "in_progress" | "completed")
            ) {
                entry["status"] = json!("pending");
            }
            entry
        })
        .collect();
    Some(json!({ "sessionUpdate": "plan", "entries": entries }))
}
