//! OpenCode's forms in the shape the question card reads. The host sorts
//! fields by name and has no place for `_meta` on a form, so each field gets
//! a name that sorts in order and tells the client what kind of form it is.
//! Answers get their own names back.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::super::tools::words;
use super::super::{list, text};

/// Dismissing this form ends the turn.
pub(super) const QUESTION: &str = "troupe_oc_q";
/// Dismissing this form only ends the web search.
pub(super) const SEARCH: &str = "troupe_oc_s";
const CUSTOM: &str = "_custom";

pub(super) struct Form {
    /// Shown name to OpenCode's name.
    names: HashMap<String, String>,
    /// Questions without options, shown as a multiple choice.
    typed: Vec<String>,
}

fn number(key: &str) -> Option<u64> {
    let digits = key.strip_prefix('q')?;
    digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok()).flatten()
}

fn options(field: &mut Value) -> Option<&mut Vec<Value>> {
    let at = if field["type"] == "array" { "/items/anyOf" } else { "/oneOf" };
    field.pointer_mut(at)?.as_array_mut()
}

impl Form {
    pub(super) fn adapt(params: &mut Value) -> Option<Self> {
        let message = text(params, "message").unwrap_or_default().to_string();
        let schema = params.get_mut("requestedSchema")?;
        let required: Vec<String> = list(schema, "required").iter().filter_map(|k| k.as_str().map(str::to_string)).collect();
        let mut fields = schema.get("properties")?.as_object()?.clone();
        if fields.is_empty() {
            return None;
        }
        let companion = |key: &str| key.strip_suffix(CUSTOM).is_some_and(|owner| fields.contains_key(owner));
        let mut keys: Vec<String> = fields.keys().filter(|k| !companion(k)).cloned().collect();
        keys.sort_by_key(|k| (number(k).unwrap_or(u64::MAX), k.clone()));
        let search = keys.len() == 1
            && matches!(keys[0].as_str(), "choice" | "provider")
            && required.contains(&keys[0])
            && (message.ends_with("Web Search") || message.ends_with("Choose a web search provider"));
        let prefix = if search { SEARCH } else { QUESTION };
        let mut form = Form { names: HashMap::new(), typed: Vec::new() };
        let mut bare = false;
        let mut shown = Map::new();
        let mut needed = Vec::new();
        let total = keys.len();
        for (n, key) in keys.iter().enumerate() {
            let mut field = fields.remove(key)?;
            let custom_key = format!("{key}{CUSTOM}");
            let custom = fields.remove(&custom_key);
            let name = format!("{prefix}{n:03}");
            if text(&field, "title").is_none() && field.is_object() {
                let title = match key.as_str() {
                    "choice" if search => "Web search".to_string(),
                    "provider" if search => "Provider".to_string(),
                    _ if number(key).is_some() && total == 1 => "Question".to_string(),
                    _ if number(key).is_some() => format!("Question {}", n + 1),
                    _ => words(key),
                };
                field["title"] = json!(title);
            }
            let mut empty = false;
            if let Some(options) = options(&mut field) {
                empty = options.is_empty();
                for option in options.iter_mut().filter(|o| o.is_object()) {
                    // The host reads the title as the label only beside a description.
                    if option["description"].as_str().is_none() {
                        option["description"] = json!("");
                    }
                }
            }
            bare |= empty && custom.is_some();
            if empty && custom.is_some() && field["type"] == "string" {
                // Without options only a multiple choice keeps its typed answer.
                field = json!({ "type": "array", "title": field["title"], "description": field["description"],
                    "items": { "anyOf": [] } });
                if field["description"].is_null() {
                    field.as_object_mut()?.remove("description");
                }
                form.typed.push(name.clone());
            }
            if required.contains(key) {
                needed.push(name.clone());
            }
            if let Some(custom) = custom {
                let other = format!("{name}{CUSTOM}");
                if required.contains(&custom_key) {
                    needed.push(other.clone());
                }
                form.names.insert(other.clone(), custom_key);
                shown.insert(other, custom);
            }
            form.names.insert(name.clone(), key.clone());
            shown.insert(name, field);
        }
        schema["properties"] = Value::Object(shown);
        schema["required"] = json!(needed);
        if bare {
            // The host drops a choice without options unless typing is allowed.
            // The client offers typing per question, from the `_custom` fields.
            super::super::object(params, "_meta").insert("cognition.ai/allowOther".into(), json!(true));
        }
        Some(form)
    }

    pub(super) fn restore(&self, content: &mut Value) {
        let Some(answers) = content.as_object_mut() else { return };
        *answers = std::mem::take(answers)
            .into_iter()
            .filter(|(name, _)| !self.typed.contains(name))
            .map(|(name, value)| (self.names.get(&name).cloned().unwrap_or(name), value))
            .collect();
    }
}
