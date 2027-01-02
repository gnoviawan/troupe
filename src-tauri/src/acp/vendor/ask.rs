//! The elicitation forms both vendors' questions, plans and trust prompts
//! become. Rune draws a form of titled choices as its question stepper, and
//! knows the reserved fields below.

use serde_json::{json, Map, Value};

use super::text;

/// The decision on a plan. Its description is the plan in Markdown.
pub(super) const PLAN_FIELD: &str = "troupe_plan_review";
pub(super) const FEEDBACK_FIELD: &str = "troupe_plan_feedback";
/// The decision on a folder. Its description is the folder.
pub(super) const TRUST_FIELD: &str = "troupe_folder_trust";

const MAX_QUESTIONS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Accept,
    Decline,
    Cancel,
}

pub(super) struct Answered {
    pub action: Action,
    content: Map<String, Value>,
}

impl Answered {
    pub(super) fn of(frame: &Value) -> Self {
        let result = &frame["result"];
        Self {
            action: match text(result, "action") {
                Some("accept") => Action::Accept,
                Some("decline") => Action::Decline,
                _ => Action::Cancel,
            },
            content: result["content"].as_object().cloned().unwrap_or_default(),
        }
    }

    pub(super) fn content(&self) -> Value {
        Value::Object(self.content.clone())
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.content
            .get(key)?
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    fn picks(&self, key: &str) -> Vec<&str> {
        match self.content.get(key) {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
            Some(Value::String(one)) => vec![one.as_str()],
            _ => Vec::new(),
        }
    }
}

fn form(message: &str, properties: Map<String, Value>, required: Vec<String>) -> Value {
    json!({
        "mode": "form",
        "message": message,
        "requestedSchema": { "type": "object", "properties": properties, "required": required },
    })
}

pub(super) struct Choice {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

pub(super) struct Question {
    pub id: String,
    pub prompt: String,
    pub multi: bool,
    pub choices: Vec<Choice>,
}

/// What the user answered to one question.
pub(super) struct Picked {
    pub id: String,
    pub choices: Vec<String>,
    pub other: Option<String>,
}

/// Questions on screen. Choices travel as their labels, which every client
/// shows as they are.
pub(super) struct Questions {
    questions: Vec<Question>,
}

fn key(n: usize) -> String {
    // The host sorts fields by name.
    format!("q{n:02}")
}

impl Questions {
    /// `None` when there is nothing to ask. Without `other`, a question needs
    /// choices.
    pub(super) fn new(mut questions: Vec<Question>, other: bool) -> Option<Self> {
        questions.retain(|q| other || !q.choices.is_empty());
        questions.truncate(MAX_QUESTIONS);
        for q in &mut questions {
            let mut seen = std::collections::HashSet::new();
            for choice in &mut q.choices {
                if choice.label.trim().is_empty() {
                    choice.label.clone_from(&choice.id);
                }
                let base = choice.label.clone();
                let mut n = 1;
                while !seen.insert(choice.label.clone()) {
                    n += 1;
                    choice.label = format!("{base} ({n})");
                }
            }
        }
        (!questions.is_empty()).then_some(Self { questions })
    }

    pub(super) fn form(&self, title: Option<&str>, other: bool) -> Value {
        let mut properties = Map::new();
        let total = self.questions.len();
        for (n, q) in self.questions.iter().enumerate() {
            let chip = if total == 1 {
                "Question".to_string()
            } else {
                format!("Question {}", n + 1)
            };
            let described = q.choices.iter().any(|c| c.description.is_some());
            let labels: Vec<&str> = q.choices.iter().map(|c| c.label.as_str()).collect();
            // The host reads `title` as the label only beside a description.
            let titled: Vec<Value> = q
                .choices
                .iter()
                .map(|c| {
                    json!({ "const": c.label, "title": c.label,
                        "description": c.description.as_deref().unwrap_or("") })
                })
                .collect();
            let mut field = json!({ "title": chip, "description": q.prompt });
            if q.multi || q.choices.is_empty() {
                field["type"] = json!("array");
                field["items"] = if described {
                    json!({ "anyOf": titled })
                } else {
                    json!({ "type": "string", "enum": labels })
                };
            } else {
                field["type"] = json!("string");
                if described {
                    field["oneOf"] = json!(titled);
                } else {
                    field["enum"] = json!(labels);
                }
            }
            properties.insert(key(n), field);
            if other {
                properties.insert(
                    format!("{}_custom", key(n)),
                    json!({ "type": "string", "title": "Other" }),
                );
            }
        }
        let message = title.unwrap_or(&self.questions[0].prompt);
        let mut form = form(message, properties, Vec::new());
        if other {
            form["_meta"] = json!({ "cognition.ai/allowOther": true });
        }
        form
    }

    pub(super) fn picked(&self, answered: &Answered) -> Vec<Picked> {
        self.questions
            .iter()
            .enumerate()
            .filter_map(|(n, q)| {
                let mut choices = Vec::new();
                let mut other = answered
                    .get(&format!("{}_custom", key(n)))
                    .map(str::to_string);
                for pick in answered.picks(&key(n)) {
                    match q.choices.iter().find(|c| c.label == pick) {
                        Some(choice) => choices.push(choice.id.clone()),
                        None if !pick.trim().is_empty() => other = Some(pick.trim().to_string()),
                        None => {}
                    }
                }
                (!choices.is_empty() || other.is_some()).then(|| Picked {
                    id: q.id.clone(),
                    choices,
                    other,
                })
            })
            .collect()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Approve,
    /// Change the plan, with what to change.
    Revise(Option<String>),
    Reject(Option<String>),
    /// Nobody decided.
    None,
}

/// A plan to review. `revise` offers a way back to planning beside rejection.
pub(super) fn plan_form(title: &str, plan: &str, revise: bool) -> Value {
    let choice = |id: &str, label: &str, about: &str| json!({ "const": id, "title": label, "description": about });
    let mut choices = vec![choice("approve", "Approve", "Start the work in this plan")];
    if revise {
        choices.push(choice("revise", "Request changes", "Keep planning"));
    }
    choices.push(choice("reject", "Reject", "Drop this plan"));
    let mut properties = Map::new();
    properties.insert(
        PLAN_FIELD.into(),
        json!({ "type": "string", "title": "Plan", "description": plan, "oneOf": choices }),
    );
    properties.insert(
        FEEDBACK_FIELD.into(),
        json!({ "type": "string", "title": "Feedback" }),
    );
    form(title, properties, vec![PLAN_FIELD.into()])
}

pub(super) fn verdict(answered: &Answered) -> Verdict {
    let feedback = answered.get(FEEDBACK_FIELD).map(str::to_string);
    match (answered.action, answered.get(PLAN_FIELD)) {
        (Action::Accept, Some("approve")) => Verdict::Approve,
        (Action::Accept, Some("revise")) => Verdict::Revise(feedback),
        (Action::Accept, Some("reject")) | (Action::Decline, _) => Verdict::Reject(feedback),
        _ => Verdict::None,
    }
}

pub(super) fn trust_form(message: &str, folder: &str) -> Value {
    let mut properties = Map::new();
    properties.insert(
        TRUST_FIELD.into(),
        json!({ "type": "string", "title": "Folder", "description": folder, "oneOf": [
            { "const": "trust", "title": "Trust folder", "description": "Load its project settings" },
            { "const": "reject", "title": "Don't trust", "description": "Keep them off" },
        ] }),
    );
    form(message, properties, vec![TRUST_FIELD.into()])
}

pub(super) fn trusts(answered: &Answered) -> bool {
    answered.action == Action::Accept && answered.get(TRUST_FIELD) == Some("trust")
}
