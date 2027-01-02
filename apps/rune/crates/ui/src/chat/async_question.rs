//! A question the agent asked without waiting for the answer (Codex `request_user_input_async`).
//! It is the question stepper in a card over the composer: it takes no focus as it appears, folds
//! to a bar, and its close button dismisses it.

use std::collections::BTreeMap;

use model::acp::approvals::PendingElicitation;
use rune::El;
use theme::Tokens;

use super::Lenses;
use super::elicitation::{Field, Form, Hooks, fields};
use super::elicitation_questions::{Shape, stepper_in};

/// What the field for an own answer is called after its question's name: `_custom` as the host
/// rewrites it, `_note` as Codex sends it.
const OWN_SUFFIXES: [&str; 2] = ["_custom", "_note"];
/// The option Codex adds for an own answer. The Other row stands for it.
const OWN_OPTION: &str = "None of the above";

fn is_choice(f: &Field) -> bool {
    matches!(f.kind.as_str(), "enum" | "multi-enum")
}

fn owner<'a>(f: &'a Field, all: &[Field]) -> Option<&'a str> {
    if f.kind != "string" {
        return None;
    }
    let owner = OWN_SUFFIXES.iter().find_map(|suffix| f.name.strip_suffix(suffix))?;
    all.iter().any(|q| q.name == owner && is_choice(q)).then_some(owner)
}

/// `question_10` after `question_2`: the host lists optional fields by name.
fn order(name: &str) -> (String, u64) {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (stem.to_owned(), name[stem.len()..].parse().unwrap_or(0))
}

/// The form as questions: picks, with or without an own answer, and plain text. `None` when a
/// field is something else.
pub fn shape(all: &[Field], message: &str) -> Option<Shape> {
    let mut shape = Shape { questions: Vec::new(), custom_for: BTreeMap::new() };
    for f in all {
        if let Some(owner) = owner(f, all) {
            shape.custom_for.insert(owner.to_owned(), f.name.clone());
        } else if is_choice(f) || f.kind == "string" {
            shape.questions.push(f.clone());
        } else {
            return None;
        }
    }
    shape.questions.sort_by_key(|q| order(&q.name));
    let single = shape.questions.len() == 1;
    for q in &mut shape.questions {
        if shape.custom_for.contains_key(&q.name) {
            q.options.retain(|(value, _, _)| value != OWN_OPTION);
        }
        // Codex repeats an option's label as its description.
        for (_, label, description) in &mut q.options {
            if description.as_deref() == Some(label.as_str()) {
                *description = None;
            }
        }
        let untitled = q.title.as_deref().is_none_or(|t| t.trim().is_empty());
        if untitled && single && q.description.is_none() && !message.trim().is_empty() {
            q.title = Some(message.to_owned());
        }
    }
    (!shape.questions.is_empty()).then_some(shape)
}

/// The card for `p`, from `asker` when a teammate asks; `more` other async questions wait behind it.
/// `None` for a form the stepper cannot draw.
#[allow(clippy::too_many_arguments)]
pub fn card<S: 'static>(t: &'static Tokens, p: &PendingElicitation, more: usize, form: &Form, phone: bool, lenses: Lenses<S>, hooks: Hooks<S>, asker: Option<&str>) -> Option<El> {
    let shape = shape(&fields(p), p.message.as_str().unwrap_or_default())?;
    let note = match more {
        0 => "Optional. You can answer now or later.".to_owned(),
        1 => "Optional. 1 more question waits after this.".to_owned(),
        n => format!("Optional. {n} more questions wait after this."),
    };
    Some(stepper_in(t, &p.request_id, shape, Some(note), p.allow_other == Some(true), form, phone, lenses, hooks, asker, true))
}
