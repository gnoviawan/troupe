//! What a Pi session asks the user: leave for a tool call, and the dialogs of
//! Pi extensions.

use serde_json::{json, Value};

use super::ask::{Action, Answered, Choice, Question, Questions};
use super::{list, text, text_content};

/// Marks the options of a question, which no policy may answer.
pub(crate) const QUESTION: &str = "__ask_question_skip__";

pub(super) fn permission(session: &str, gate: &Value) -> Value {
    let tool = text(gate, "tool").unwrap_or("tool");
    let kind = text(gate, "kind").unwrap_or("other");
    let files: Vec<Value> = list(gate, "files")
        .iter()
        .filter_map(Value::as_str)
        .map(|path| json!({ "path": path }))
        .collect();
    let mut input = gate["input"].clone();
    let first = files
        .first()
        .and_then(|f| text(f, "path"))
        .map(str::to_string);
    if let (Some(path), true) = (&first, input.is_object()) {
        input["file_path"] = json!(path);
    }
    let title = match (kind, &first) {
        ("execute", _) => text(&input, "command").unwrap_or(tool).to_string(),
        (_, Some(path)) => format!("{tool} {path}"),
        _ => tool.to_string(),
    };
    let mut call = json!({
        "toolCallId": text(gate, "id").unwrap_or("pi-tool"),
        "title": title,
        "kind": kind,
        "status": "pending",
        "rawInput": input,
    });
    if !files.is_empty() {
        call["locations"] = json!(files);
    }
    json!({ "sessionId": session, "toolCall": call, "options": [
        { "optionId": "allow", "name": "Allow once", "kind": "allow_once" },
        { "optionId": "reject", "name": "Reject", "kind": "reject_once" },
    ] })
}

pub(super) fn chosen(frame: &Value) -> Option<&str> {
    let outcome = &frame["result"]["outcome"];
    (outcome["outcome"] == "selected")
        .then(|| outcome["optionId"].as_str())
        .flatten()
}

pub(super) type Read = Box<dyn FnOnce(&Answered) -> Value + Send>;

fn options(dialog: &Value) -> Vec<String> {
    list(dialog, "options")
        .iter()
        .map(|o| o.as_str().map_or_else(|| o.to_string(), str::to_string))
        .collect()
}

fn prompt_of(dialog: &Value) -> String {
    let title = text(dialog, "title").unwrap_or("Pi asks");
    match text(dialog, "message") {
        Some(message) => format!("{title}\n\n{message}"),
        None => title.to_string(),
    }
}

fn choices(prompt: String, labels: Vec<(String, String)>) -> Option<(Value, Questions)> {
    let questions = Questions::new(
        vec![Question {
            id: "q".into(),
            prompt: prompt.clone(),
            multi: false,
            choices: labels
                .into_iter()
                .map(|(id, label)| Choice {
                    id,
                    label,
                    description: None,
                })
                .collect(),
        }],
        false,
    )?;
    Some((questions.form(Some(&prompt), false), questions))
}

fn pick(questions: &Questions, answered: &Answered) -> Option<String> {
    if answered.action != Action::Accept {
        return None;
    }
    questions
        .picked(answered)
        .into_iter()
        .next()?
        .choices
        .into_iter()
        .next()
}

/// A dialog as a form. The reader gives Pi's answer, or null to cancel.
pub(super) fn form(dialog: &Value) -> Option<(Value, Read)> {
    let prompt = prompt_of(dialog);
    match text(dialog, "method")? {
        "confirm" => {
            let labels = vec![("yes".into(), "Yes".into()), ("no".into(), "No".into())];
            let (form, questions) = choices(prompt, labels)?;
            Some((
                form,
                Box::new(move |a| match pick(&questions, a) {
                    Some(said) => json!({ "confirmed": said == "yes" }),
                    None => Value::Null,
                }),
            ))
        }
        "select" => {
            let labels = options(dialog)
                .into_iter()
                .map(|o| (o.clone(), o))
                .collect();
            let (form, questions) = choices(prompt, labels)?;
            Some((
                form,
                Box::new(move |a| {
                    pick(&questions, a).map_or(Value::Null, |value| json!({ "value": value }))
                }),
            ))
        }
        method @ ("input" | "editor") => {
            let kept = text(dialog, "prefill").unwrap_or_default().to_string();
            let mut field = json!({ "type": "string", "title": "Answer" });
            if let Some(hint) = text(dialog, "placeholder") {
                field["description"] = json!(hint);
            } else if method == "editor" && !kept.is_empty() {
                field["description"] =
                    json!(format!("Leave empty to keep the current text:\n\n{kept}"));
            }
            let form = json!({ "mode": "form", "message": prompt, "requestedSchema": {
                "type": "object", "properties": { "answer": field }, "required": [] } });
            Some((
                form,
                Box::new(move |a| {
                    if a.action != Action::Accept {
                        return Value::Null;
                    }
                    let content = a.content();
                    let said = content["answer"].as_str().unwrap_or_default();
                    json!({ "value": if said.is_empty() { kept.as_str() } else { said } })
                }),
            ))
        }
        _ => None,
    }
}

/// A dialog for a session that shows no forms. The marker keeps policies
/// from choosing for the user.
pub(super) fn fallback(session: &str, id: &str, dialog: &Value) -> Option<Value> {
    let mut offered: Vec<Value> = match text(dialog, "method")? {
        "confirm" => vec![
            json!({ "optionId": "yes", "name": "Yes", "kind": "allow_once" }),
            json!({ "optionId": "no", "name": "No", "kind": "reject_once" }),
        ],
        "select" => options(dialog)
            .into_iter()
            .enumerate()
            .map(|(n, o)| json!({ "optionId": format!("choice-{n}"), "name": o, "kind": "allow_once" }))
            .collect(),
        _ => return None,
    };
    if offered.is_empty() {
        return None;
    }
    offered.push(json!({ "optionId": QUESTION, "name": "Skip", "kind": "reject_once" }));
    let mut call = json!({ "toolCallId": id, "kind": "other", "status": "pending",
        "title": text(dialog, "title").unwrap_or("Pi asks") });
    if let Some(message) = text(dialog, "message") {
        call["content"] = json!([text_content(message)]);
    }
    Some(json!({ "sessionId": session, "toolCall": call, "options": offered }))
}

pub(super) fn fallback_answer(dialog: &Value, frame: &Value) -> Value {
    match chosen(frame) {
        Some("yes") => json!({ "confirmed": true }),
        Some("no") => json!({ "confirmed": false }),
        Some(choice) => choice
            .strip_prefix("choice-")
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| options(dialog).into_iter().nth(n))
            .map_or(Value::Null, |value| json!({ "value": value })),
        None => Value::Null,
    }
}
