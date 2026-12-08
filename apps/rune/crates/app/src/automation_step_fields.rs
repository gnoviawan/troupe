//! Agent timeout and max attempts (`AgentForm.tsx`) and MCP tool arguments
//! (`McpToolForm.tsx` when the tool has no input schema). Name and value rows match
//! `NamedTemplates` in `node-forms.tsx`.

use model::automations::NamedTemplate;
use model::automations::NodeSpec;
use model::automations::draft::Draft;
use rune::{El, TextEdit, Tx, col, row, text};
use theme::Tokens;
use ui::automations::glyph;
use ui::type_::{TEXT_XS, sans};
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;

/// `AGENT_MAX_TIMEOUT_MS` and `AGENT_MAX_ATTEMPTS` (`checks.ts` `LIMITS`).
const AGENT_MAX_TIMEOUT_MS: u64 = 900_000;
const AGENT_MAX_ATTEMPTS: u64 = 3;
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// The tool's input, one key per argument. A value that is a single {{ }} keeps its type.
const ARGUMENTS_HELP: &str =
    "The tool's input, one key per argument. A value that is a single {{ }} keeps its type.";

/// Text the agent and MCP inspectors edit on top of the shared `a`/`b`/`c` fields.
#[derive(Debug, Default)]
pub struct StepFields {
    pub timeout: TextEdit,
    pub attempts: TextEdit,
    pub args: Vec<(TextEdit, TextEdit)>,
}

fn edits(s: &mut State) -> &mut StepFields {
    &mut s
        .automations
        .editor
        .as_mut()
        .expect("the editor is open")
        .step
}

fn seconds_text(ms: u64) -> String {
    let v = ms as f64 / 1000.0;
    if v.fract() == 0.0 {
        format!("{}", v as u64)
    } else {
        format!("{v}")
    }
}

/// Why a Timeout field cannot be saved (`SecondsField` and `timeoutError`).
pub fn timeout_problem(text: &str) -> Option<&'static str> {
    let text = text.trim();
    let Ok(n) = text.parse::<f64>() else {
        return Some("Enter a number of seconds");
    };
    if !n.is_finite() || n < 0.0 {
        return Some("Enter a number of seconds");
    }
    let ms = n * 1000.0;
    if !ms.is_finite() || ms.round() > MAX_SAFE {
        return Some("That is too long");
    }
    let ms = ms.round() as u64;
    if !(1..=AGENT_MAX_TIMEOUT_MS).contains(&ms) {
        Some("Between 1 and 900 seconds")
    } else {
        None
    }
}

/// Why a Max attempts field cannot be saved (`NumberField` and `maxAttemptsError`).
pub fn attempts_problem(text: &str) -> Option<&'static str> {
    let text = text.trim();
    let Ok(n) = text.parse::<f64>() else {
        return Some("Enter a whole number");
    };
    if !n.is_finite() || n < 0.0 || n.fract() != 0.0 || n > 4_294_967_295.0 {
        return Some("Enter a whole number");
    }
    let n = n as u64;
    if !(1..=AGENT_MAX_ATTEMPTS).contains(&n) {
        Some("Between 1 and 3")
    } else {
        None
    }
}

fn timeout_ms_of(text: &str) -> Option<u64> {
    timeout_problem(text).is_none().then(|| {
        let n: f64 = text.trim().parse().unwrap_or(0.0);
        (n * 1000.0).round() as u64
    })
}

fn attempts_of(text: &str) -> Option<u64> {
    attempts_problem(text)
        .is_none()
        .then(|| text.trim().parse::<f64>().unwrap_or(0.0) as u64)
}

/// Empty or repeated argument names (`nameErrors` in `checks.ts`).
pub fn argument_name_errors(names: &[String]) -> Vec<Option<String>> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Some("Needs a name".to_owned());
            }
            names[..index]
                .iter()
                .any(|earlier| earlier.trim() == trimmed)
                .then(|| format!("{trimmed} is already used"))
        })
        .collect()
}

/// The step fields for `id`, or empty when that card has none.
pub fn load(draft: &Draft, id: &str) -> StepFields {
    let Some(node) = draft.doc.graph.node(id) else {
        return StepFields::default();
    };
    match &node.spec {
        NodeSpec::Agent {
            timeout_ms,
            max_attempts,
            ..
        } => StepFields {
            timeout: TextEdit::new(seconds_text(*timeout_ms)),
            attempts: TextEdit::new(max_attempts.to_string()),
            args: Vec::new(),
        },
        NodeSpec::McpTool { arguments, .. } => StepFields {
            args: arguments
                .iter()
                .map(|arg| (TextEdit::new(&arg.name), TextEdit::new(&arg.value)))
                .collect(),
            ..StepFields::default()
        },
        _ => StepFields::default(),
    }
}

/// Writes a valid timeout, a valid attempt count, and the argument rows into `spec`.
/// A number the field refuses keeps the value the draft already has.
pub fn apply(spec: &mut NodeSpec, step: &StepFields) {
    match spec {
        NodeSpec::Agent {
            timeout_ms,
            max_attempts,
            ..
        } => {
            if let Some(ms) = timeout_ms_of(&step.timeout.text) {
                *timeout_ms = ms;
            }
            if let Some(n) = attempts_of(&step.attempts.text) {
                *max_attempts = n;
            }
        }
        NodeSpec::McpTool { arguments, .. } => {
            *arguments = step
                .args
                .iter()
                .map(|(name, value)| NamedTemplate {
                    name: name.text.clone(),
                    value: value.text.clone(),
                })
                .collect();
        }
        _ => {}
    }
}

pub fn add_argument(spec: &mut NodeSpec) {
    if let NodeSpec::McpTool { arguments, .. } = spec {
        arguments.push(NamedTemplate {
            name: String::new(),
            value: String::new(),
        });
    }
}

pub fn remove_argument(spec: &mut NodeSpec, index: usize) {
    if let NodeSpec::McpTool { arguments, .. } = spec
        && index < arguments.len()
    {
        arguments.remove(index);
    }
}

fn caption(t: &Tokens, label: &str) -> El {
    text(label.to_owned())
        .font(sans(12.0, 500.0, 16.0))
        .color(t.colors.muted_foreground)
}

fn problem_text(t: &Tokens, problem: &str) -> El {
    text(problem.to_owned())
        .font(TEXT_XS)
        .color(t.colors.destructive)
}

fn number_field(
    t: &Tokens,
    label: &str,
    edit: &TextEdit,
    key: &str,
    suffix: Option<&str>,
    problem: Option<&str>,
    lens: fn(&mut State) -> &mut TextEdit,
) -> El {
    let mut input = Input::new(edit)
        .label(label.to_owned())
        .invalid(problem.is_some())
        .build(t)
        .key(key.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .on_edit(lens)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.automation_commit_fields());
    if let Some(suffix) = suffix {
        input = row().w_full().gap(6.0).items_center().child(input).child(
            text(suffix.to_owned())
                .font(TEXT_XS)
                .color(t.colors.muted_foreground),
        );
    }
    let mut field = col()
        .w_full()
        .gap(4.0)
        .child(caption(t, label))
        .child(input);
    if let Some(problem) = problem {
        field = field.child(problem_text(t, problem));
    }
    field
}

fn lens_timeout(s: &mut State) -> &mut TextEdit {
    &mut edits(s).timeout
}

fn lens_attempts(s: &mut State) -> &mut TextEdit {
    &mut edits(s).attempts
}

/// Timeout and Max attempts under an agent step's other fields.
pub fn agent_limits(t: &'static Tokens, step: &StepFields) -> El {
    row()
        .w_full()
        .gap(10.0)
        .child(
            number_field(
                t,
                "Timeout",
                &step.timeout,
                "automation-agent-timeout",
                Some("seconds"),
                timeout_problem(&step.timeout.text),
                lens_timeout,
            )
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            number_field(
                t,
                "Max attempts",
                &step.attempts,
                "automation-agent-attempts",
                None,
                attempts_problem(&step.attempts.text),
                lens_attempts,
            )
            .grow(1.0)
            .min_w(0.0),
        )
}

fn reload(s: &mut State) {
    let id = s
        .automations
        .editor
        .as_ref()
        .and_then(|editor| editor.inspected.clone())
        .unwrap_or_default();
    s.automation_inspect(Some(id));
}

/// Argument name and value rows, then Add argument. Schema fields and Other arguments
/// need the tool's input schema, which this inspector does not list.
pub fn mcp_arguments(t: &'static Tokens, fields: &StepFields, saving: bool) -> El {
    let c = &t.colors;
    let names: Vec<String> = fields
        .args
        .iter()
        .map(|(name, _)| name.text.clone())
        .collect();
    let errors = argument_name_errors(&names);
    let mut section = col()
        .key("automation-mcp-arguments")
        .w_full()
        .gap(8.0)
        .child(caption(t, "Arguments"));
    for (index, (name, value)) in fields.args.iter().enumerate() {
        let remove_target = if name.text.trim().is_empty() {
            (index + 1).to_string()
        } else {
            name.text.trim().to_owned()
        };
        let remove_label = format!("Remove argument {remove_target}");
        let name_input = Input::new(name)
            .label(format!("Argument {} name", index + 1))
            .placeholder("Name")
            .invalid(errors[index].is_some())
            .build(t)
            .key(format!("automation-mcp-arg-{index}-name"))
            .grow(1.0)
            .min_w(0.0)
            .on_edit(move |s: &mut State| &mut edits(s).args[index].0)
            .on_submit(|s: &mut State, _tx: &mut Tx| s.automation_commit_fields());
        let remove = Button::icon_only(glyph("X"), remove_label, ButtonSize::IconSm)
            .variant(ButtonVariant::Ghost)
            .disabled(saving)
            .build(t)
            .key(format!("automation-mcp-arg-{index}-remove"))
            .on_press(move |s: &mut State| {
                let id = s
                    .automations
                    .editor
                    .as_ref()
                    .and_then(|editor| editor.inspected.clone())
                    .unwrap_or_default();
                s.automation_set_spec(&id, |spec| remove_argument(spec, index));
                reload(s);
            });
        let value_input = Input::new(value)
            .label(format!("Argument {} value", index + 1))
            .build(t)
            .key(format!("automation-mcp-arg-{index}-value"))
            .on_edit(move |s: &mut State| &mut edits(s).args[index].1)
            .on_submit(|s: &mut State, _tx: &mut Tx| s.automation_commit_fields());
        let mut card = col()
            .key(format!("automation-mcp-arg-{index}"))
            .w_full()
            .gap(6.0)
            .padding(8.0)
            .radius(8.0)
            .border(1.0, c.border)
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .items_center()
                    .child(name_input)
                    .child(remove),
            );
        if let Some(err) = &errors[index] {
            card = card.child(problem_text(t, err));
        }
        section = section.child(card.child(value_input));
    }
    section = section.child(
        text(ARGUMENTS_HELP.to_owned())
            .font(TEXT_XS)
            .color(c.muted_foreground),
    );
    let add = Button::new("Add argument")
        .icon(glyph("Plus"))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .disabled(saving)
        .build(t)
        .key("automation-mcp-arg-add")
        .on_press(|s: &mut State| {
            let id = s
                .automations
                .editor
                .as_ref()
                .and_then(|editor| editor.inspected.clone())
                .unwrap_or_default();
            s.automation_set_spec(&id, add_argument);
            reload(s);
        });
    section.child(row().w_full().child(add))
}

/// Timeout and attempts, or argument rows, after the kind's other fields and before Apply.
pub fn after_kind(
    t: &'static Tokens,
    step: &StepFields,
    saving: bool,
    spec: &NodeSpec,
    body: El,
) -> El {
    match spec {
        NodeSpec::Agent { .. } => body.child(agent_limits(t, step)),
        NodeSpec::McpTool { .. } => body.child(mcp_arguments(t, step, saving)),
        _ => body,
    }
}
