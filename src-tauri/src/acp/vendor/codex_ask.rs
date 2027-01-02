//! Codex's questions in the shape the chat's question stepper reads.
//!
//! Codex sends each question with its text in `title`, its short header in
//! `description`, a "None of the above" choice and a `<id>_note` field for an
//! own answer. The stepper wants the header in `title`, the text in
//! `description` and an optional `<id>_custom` field.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::super::{ask, list, object, text};

const OTHER: &str = "None of the above";
const OTHER_HINT: &str = "Provide a different answer in the note field.";
const ALLOW_OTHER: &str = "cognition.ai/allowOther";

/// One question on screen.
struct Question {
    id: String,
    choices: Vec<String>,
    /// Codex's field for an own answer.
    note: Option<String>,
}

/// How the answers to a translated form go back.
pub(super) struct Asked(Vec<Question>);

fn custom(id: &str) -> String {
    format!("{id}_custom")
}

fn codex(field: &Value) -> &Value {
    &field["_meta"]["codex"]
}

fn is_note(field: &Value) -> bool {
    text(codex(field), "role") == Some("user_note")
}

/// Rewrite `params` of an `elicitation/create`. `None` leaves it as it came:
/// it is no question form of Codex, asks for a secret, or has nothing the
/// stepper can show.
pub(super) fn translate(params: &mut Value) -> Option<Asked> {
    if text(params, "mode") != Some("form") || !codex(params).is_object() {
        return None;
    }
    let fields = params["requestedSchema"]["properties"].as_object()?;
    if fields
        .values()
        .any(|field| codex(field)["isSecret"] == Value::Bool(true))
    {
        log::info!("[acp-vendor] a codex form asks for a secret; shown as it came");
        return None;
    }
    let mut notes = HashMap::new();
    for (name, field) in fields {
        if text(field, "type") != Some("string") {
            return None;
        }
        if is_note(field) {
            notes.insert(text(codex(field), "questionId")?, name.as_str());
        } else if !codex(field)["isOther"].is_boolean() {
            return None;
        }
    }
    let mut questions = Vec::new();
    let mut shown = Map::new();
    for (id, field) in fields.iter().filter(|(_, field)| !is_note(field)) {
        let reserved = [ask::PLAN_FIELD, ask::FEEDBACK_FIELD, ask::TRUST_FIELD];
        if id.is_empty()
            || reserved.contains(&id.as_str())
            || fields.get(&custom(id)).is_some_and(|other| !is_note(other))
        {
            return None;
        }
        let note = notes.get(id.as_str()).map(|note| (*note).to_string());
        let mut choices = Vec::new();
        let mut options = Vec::new();
        for option in list(field, "oneOf") {
            let value = option["const"].as_str()?;
            let about = text(option, "description");
            if note.is_some() && value == OTHER && about == Some(OTHER_HINT) {
                continue;
            }
            choices.push(value.to_string());
            // Without a description the host shows the label twice.
            options.push(json!({ "const": value, "title": value,
                "description": about.unwrap_or_default() }));
        }
        let prompt = text(field, "title").unwrap_or(id);
        let header = text(field, "description").unwrap_or(prompt);
        let mut out = json!({ "title": header, "description": prompt, "_meta": field["_meta"] });
        if choices.is_empty() {
            if note.is_some() || field.get("oneOf").is_some() || field.get("enum").is_some() {
                return None;
            }
            out["type"] = json!("array");
            out["items"] = json!({ "type": "string", "enum": [] });
        } else {
            out["type"] = json!("string");
            out["oneOf"] = Value::Array(options);
        }
        shown.insert(id.clone(), out);
        if note.is_some() || choices.is_empty() {
            let mut other = json!({ "type": "string", "title": "Other" });
            if let Some(note) = &note {
                other["_meta"] = fields[note]["_meta"].clone();
            }
            shown.insert(custom(id), other);
        }
        questions.push(Question {
            id: id.clone(),
            choices,
            note,
        });
    }
    if questions.iter().all(|q| q.choices.is_empty()) {
        return None;
    }
    // The host shows a question without choices only when every question of
    // the form takes an own answer.
    let open = questions.iter().any(|q| q.choices.is_empty());
    if open
        && questions
            .iter()
            .any(|q| !q.choices.is_empty() && q.note.is_none())
    {
        return None;
    }
    params["requestedSchema"]["properties"] = Value::Object(shown);
    if open {
        object(params, "_meta").insert(ALLOW_OTHER.into(), json!(true));
    }
    log::info!(
        "[acp-vendor] {} codex question(s) shown in the stepper",
        questions.len()
    );
    Some(Asked(questions))
}

fn words(value: Option<Value>) -> Vec<String> {
    let all = match value {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many
            .into_iter()
            .filter_map(|one| one.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    };
    all.into_iter().filter(|w| !w.trim().is_empty()).collect()
}

impl Asked {
    /// Put the answers of an accepted form back into Codex's fields.
    pub(super) fn answer(self, frame: &mut Value) {
        if text(&frame["result"], "action") != Some("accept") {
            return;
        }
        let Some(content) = frame["result"]
            .get_mut("content")
            .and_then(Value::as_object_mut)
        else {
            return;
        };
        for question in self.0 {
            let picked = words(content.remove(&question.id));
            if question.choices.is_empty() {
                let said = words(content.remove(&custom(&question.id)));
                let said = if said.is_empty() { picked } else { said };
                if !said.is_empty() {
                    content.insert(question.id, json!(said.join("\n")));
                }
                continue;
            }
            let Some(note) = question.note else {
                if let Some(pick) = picked.into_iter().next() {
                    content.insert(question.id, json!(pick));
                }
                continue;
            };
            let mut own = words(content.remove(&custom(&question.id)));
            let mut pick = None;
            for value in picked {
                if question.choices.contains(&value) {
                    pick.get_or_insert(value);
                } else {
                    own.push(value);
                }
            }
            if !own.is_empty() {
                content.insert(note, json!(own.join("\n")));
                pick.get_or_insert_with(|| OTHER.to_string());
            }
            if let Some(pick) = pick {
                content.insert(question.id, json!(pick));
            }
        }
    }
}

#[cfg(test)]
#[path = "codex_ask_tests.rs"]
mod tests;
