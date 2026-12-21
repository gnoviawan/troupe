//! Agent timeout and max attempts (`AgentForm.tsx`) and MCP tool arguments
//! (`McpToolForm.tsx` when the tool has no input schema). Name and value rows match
//! `NamedTemplates` in `node-forms.tsx`.

use ui::overlay::FieldMenu as _;
use model::automations::NamedTemplate;
use model::automations::NodeSpec;
use model::automations::draft::Draft;
use rune::{El, TextEdit, Tx, col, row, text};
use theme::Tokens;
use ui::automations::glyph;
use ui::type_::{TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;

/// `AGENT_MAX_TIMEOUT_MS`, `mcpMaxTimeoutMs` and `AGENT_MAX_ATTEMPTS` (`checks.ts` `LIMITS`).
const AGENT_MAX_TIMEOUT_MS: u64 = 6 * 60 * 60 * 1000;
const MCP_MAX_TIMEOUT_MS: u64 = 300_000;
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
    /// The agent output schema as JSON text.
    pub schema_json: TextEdit,
}

fn edits(s: &mut State) -> &mut StepFields {
    &mut s
        .session.automations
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

/// Why an agent Timeout field cannot be saved (`timeoutError` with the agent max).
pub fn timeout_problem(text: &str) -> Option<&'static str> {
    timeout_limit(text, AGENT_MAX_TIMEOUT_MS, "Between 1 and 21600 seconds (6 h)")
}

/// Why an MCP Timeout field cannot be saved (`timeoutError` with `mcpMaxTimeoutMs`).
pub fn mcp_timeout_problem(text: &str) -> Option<&'static str> {
    timeout_limit(text, MCP_MAX_TIMEOUT_MS, "Between 1 and 300 seconds (5 min)")
}

fn timeout_limit(text: &str, max_ms: u64, range: &'static str) -> Option<&'static str> {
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
    if !(1..=max_ms).contains(&ms) {
        Some(range)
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

fn timeout_ms_of(text: &str, check: fn(&str) -> Option<&'static str>) -> Option<u64> {
    check(text).is_none().then(|| {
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
            output_schema,
            ..
        } => StepFields {
            timeout: TextEdit::new(seconds_text(*timeout_ms)),
            attempts: TextEdit::new(max_attempts.to_string()),
            schema_json: TextEdit::new(
                serde_json::to_string_pretty(output_schema).unwrap_or_default(),
            ),
            args: Vec::new(),
        },
        NodeSpec::McpTool {
            arguments,
            timeout_ms,
            ..
        } => StepFields {
            timeout: TextEdit::new(seconds_text(*timeout_ms)),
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
///
/// `schema` is the tool's input schema when the host has listed one. Empty values
/// are dropped only then, so a manual row can keep a name with no value.
pub fn apply(spec: &mut NodeSpec, step: &StepFields, schema: Option<&serde_json::Value>) {
    match spec {
        NodeSpec::Agent {
            timeout_ms,
            max_attempts,
            output_schema,
            ..
        } => {
            if let Some(ms) = timeout_ms_of(&step.timeout.text, timeout_problem) {
                *timeout_ms = ms;
            }
            if let Some(n) = attempts_of(&step.attempts.text) {
                *max_attempts = n;
            }
            crate::automation_output_schema::apply_json(output_schema, &step.schema_json.text);
        }
        NodeSpec::McpTool {
            arguments,
            timeout_ms,
            ..
        } => {
            if let Some(ms) = timeout_ms_of(&step.timeout.text, mcp_timeout_problem) {
                *timeout_ms = ms;
            }
            let drop_empty = schema
                .and_then(model::automations::tool_arguments::argument_fields)
                .is_some();
            *arguments = step
                .args
                .iter()
                .filter(|(_, value)| !drop_empty || !value.text.is_empty())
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
        .font(TEXT_XS_MEDIUM)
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
        .on_edit_menu(lens)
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
        .session.automations
        .editor
        .as_ref()
        .and_then(|editor| editor.inspected.clone())
        .unwrap_or_default();
    s.automation_inspect(Some(id));
}

/// Argument rows, or one field per property when the tool's input schema names them.
pub fn mcp_arguments(
    t: &'static Tokens,
    fields: &StepFields,
    saving: bool,
    schema: Option<&serde_json::Value>,
) -> El {
    if let Some(declared) = schema.and_then(model::automations::tool_arguments::argument_fields) {
        return schema_arguments(t, fields, saving, &declared, schema.expect("schema"));
    }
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
            .on_edit_menu(move |s: &mut State| &mut edits(s).args[index].0)
            .on_submit(|s: &mut State, _tx: &mut Tx| s.automation_commit_fields());
        let remove = Button::icon_only(glyph("X"), remove_label, ButtonSize::IconSm)
            .variant(ButtonVariant::Ghost)
            .disabled(saving)
            .build(t)
            .key(format!("automation-mcp-arg-{index}-remove"))
            .on_press(move |s: &mut State| {
                let id = s
                    .session.automations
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
            .on_edit_menu(move |s: &mut State| &mut edits(s).args[index].1)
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
                .session.automations
                .editor
                .as_ref()
                .and_then(|editor| editor.inspected.clone())
                .unwrap_or_default();
            s.automation_set_spec(&id, add_argument);
            reload(s);
        });
    section.child(row().w_full().child(add))
}

fn schema_arguments(
    t: &'static Tokens,
    fields: &StepFields,
    saving: bool,
    declared: &[model::automations::tool_arguments::ArgumentField],
    schema: &serde_json::Value,
) -> El {
    let c = &t.colors;
    let mut section = col()
        .key("automation-mcp-arguments")
        .w_full()
        .gap(8.0)
        .child(caption(t, "Arguments"))
        .child(
            text("A value that is a single {{ }} keeps the type of what it reads.".to_owned())
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    for field in declared {
        let Some(index) = fields
            .args
            .iter()
            .position(|(name, _)| name.text == field.name)
        else {
            continue;
        };
        let value = &fields.args[index].1;
        let problem = (field.required && value.text.is_empty())
            .then_some("Required")
            .or_else(|| model::automations::tool_arguments::argument_error(field, &value.text));
        let input = Input::new(value)
            .label(field.name.clone())
            .placeholder(if field.required { "Required" } else { "" })
            .invalid(problem.is_some())
            .build(t)
            .key(format!("automation-mcp-schema-{}", field.name))
            .on_edit_menu(move |s: &mut State| &mut edits(s).args[index].1)
            .on_submit(|s: &mut State, _| s.automation_commit_fields());
        let mut block = col()
            .w_full()
            .gap(4.0)
            .child(caption(t, &field.name))
            .child(input);
        if let Some(detail) = &field.description {
            block = block.child(text(detail.clone()).font(TEXT_XS).color(c.muted_foreground));
        }
        if let Some(problem) = problem {
            block = block.child(problem_text(t, problem));
        }
        let _ = saving;
        section = section.child(block);
    }
    if model::automations::tool_arguments::takes_other_arguments(schema) {
        section = section.child(
            text("Names the tool's input does not declare stay in Other arguments.".to_owned())
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    }
    section
}

/// The tool input schema stored for `server` and `tool`, when the host has listed it.
pub fn tool_input_schema(
    tools: &std::collections::BTreeMap<String, serde_json::Value>,
    server_id: &str,
    tool: &str,
) -> Option<serde_json::Value> {
    tools
        .get(server_id)
        .and_then(|list| list.as_array())
        .and_then(|list| {
            list.iter()
                .find(|item| item.get("name").and_then(|n| n.as_str()) == Some(tool))
        })
        .and_then(|tool| tool.get("inputSchema").cloned())
}

/// The JSON box follows a schema edit made outside that box (kind, Add field, undo).
pub fn sync_schema_json(step: &mut StepFields, spec: &NodeSpec) {
    let NodeSpec::Agent { output_schema, .. } = spec else {
        return;
    };
    let text = serde_json::to_string_pretty(output_schema).unwrap_or_default();
    if step.schema_json.text != text {
        step.schema_json = TextEdit::new(text);
    }
}

/// Adds a value row for each schema property that the step does not already store.
pub fn ensure_schema_args(step: &mut StepFields, schema: &serde_json::Value) {
    let Some(declared) = model::automations::tool_arguments::argument_fields(schema) else {
        return;
    };
    for field in declared {
        if step.args.iter().any(|(name, _)| name.text == field.name) {
            continue;
        }
        step.args
            .push((TextEdit::new(field.name), TextEdit::new(String::new())));
    }
}

/// Timeout, output schema, or argument rows, after the kind's other fields and before Apply.
pub fn after_kind(
    t: &'static Tokens,
    step: &StepFields,
    saving: bool,
    spec: &NodeSpec,
    schema: Option<&serde_json::Value>,
    layer: &mut Vec<El>,
    ed: &crate::automation_editor::EditorUi,
    body: El,
) -> El {
    match spec {
        NodeSpec::Agent { .. } => body
            .child(crate::automation_output_schema::section(t, ed, layer))
            .child(agent_limits(t, step)),
        NodeSpec::McpTool { .. } => {
            body.child(mcp_arguments(t, step, saving, schema))
                .child(number_field(
                    t,
                    "Timeout",
                    &step.timeout,
                    "automation-mcp-timeout",
                    Some("seconds"),
                    mcp_timeout_problem(&step.timeout.text),
                    lens_timeout,
                ))
        }
        _ => body,
    }
}
