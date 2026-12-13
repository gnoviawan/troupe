//! The inspector's text fields (`canvas/inspector/*`): what each one holds for a card's kind,
//! read from the draft and written back into a spec, and the choices that change a spec at once.

use model::automations::draft::Draft;
use model::automations::{
    ConditionOp, HttpMethod, MergeMode, NamedTemplate, NodeSpec, Schedule, TRIGGER, Trigger,
};
use rune::TextEdit;

/// The inspector's text fields for one card; what each holds depends on the card's kind.
#[derive(Debug, Default)]
pub struct Fields {
    pub card: String,
    pub label: TextEdit,
    pub a: TextEdit,
    pub b: TextEdit,
    pub c: TextEdit,
    pub pairs: Vec<(TextEdit, TextEdit)>,
}

fn pairs_of(items: &[NamedTemplate]) -> Vec<(TextEdit, TextEdit)> {
    items
        .iter()
        .map(|item| (TextEdit::new(&item.name), TextEdit::new(&item.value)))
        .collect()
}

fn templates_of(pairs: &[(TextEdit, TextEdit)]) -> Vec<NamedTemplate> {
    pairs
        .iter()
        .map(|(name, value)| NamedTemplate {
            name: name.text.clone(),
            value: value.text.clone(),
        })
        .collect()
}

fn ms_text(ms: u64, unit: f64) -> String {
    let v = ms as f64 / unit;
    if v.fract() == 0.0 {
        format!("{}", v as u64)
    } else {
        format!("{v}")
    }
}

/// The text fields for `id` as the draft holds it.
pub(crate) fn fields_of(draft: &Draft, id: &str) -> Fields {
    let mut f = Fields {
        card: id.to_owned(),
        ..Fields::default()
    };
    let set = |e: &mut TextEdit, s: &str| *e = TextEdit::new(s);
    if id == TRIGGER {
        match &draft.doc.trigger {
            Trigger::Schedule {
                schedule: Schedule::Every { every_ms, .. },
            } => set(&mut f.a, &ms_text(*every_ms, 60_000.0)),
            Trigger::Schedule {
                schedule: Schedule::Cron { expr, timezone },
            } => {
                set(&mut f.a, expr);
                set(&mut f.b, timezone);
            }
            Trigger::Schedule {
                schedule: Schedule::At { at },
            } => set(
                &mut f.a,
                &model::automations::format::local_input(
                    *at,
                    crate::automations_view::offset_min(),
                ),
            ),
            Trigger::Manual => {}
        }
        return f;
    }
    let Some(node) = draft.doc.graph.node(id) else {
        return f;
    };
    set(&mut f.label, &node.label);
    match &node.spec {
        NodeSpec::Http {
            url,
            headers,
            allowed_hosts,
            body,
            ..
        } => {
            set(&mut f.a, url);
            set(&mut f.b, &allowed_hosts.join(", "));
            set(&mut f.c, body.as_deref().unwrap_or_default());
            f.pairs = pairs_of(headers);
        }
        NodeSpec::Agent {
            agent_id,
            prompt,
            model,
            ..
        } => {
            set(&mut f.a, agent_id);
            set(&mut f.b, prompt);
            set(&mut f.c, model.as_deref().unwrap_or_default());
        }
        NodeSpec::Condition { left, right, .. } => {
            set(&mut f.a, left);
            set(&mut f.b, right.as_deref().unwrap_or_default());
        }
        NodeSpec::Fail { message } => set(&mut f.a, message),
        NodeSpec::ForEach {
            items,
            max_iterations,
        } => {
            set(&mut f.a, items);
            set(&mut f.b, &max_iterations.to_string());
        }
        NodeSpec::Wait { duration_ms } => set(&mut f.a, &ms_text(*duration_ms, 1000.0)),
        NodeSpec::Approval {
            message,
            timeout_ms,
        } => {
            set(&mut f.a, message);
            set(&mut f.b, &ms_text(*timeout_ms, 3_600_000.0));
        }
        NodeSpec::McpTool {
            server_id, tool, ..
        } => {
            set(&mut f.a, server_id);
            set(&mut f.b, tool);
        }
        NodeSpec::Transform { fields } => {
            f.pairs = pairs_of(fields);
        }
        NodeSpec::Merge { .. } => {}
    }
    f
}

/// `spec` with the inspector's text fields read into it; a number that does not parse keeps
/// the old value.
pub(crate) fn spec_from(spec: &NodeSpec, f: &Fields) -> NodeSpec {
    let (a, b, c) = (f.a.text.clone(), f.b.text.clone(), f.c.text.clone());
    let num = |text: &str, unit: f64, old: u64| {
        text.trim()
            .parse::<f64>()
            .map_or(old, |v| (v * unit).round() as u64)
    };
    let mut spec = spec.clone();
    match &mut spec {
        NodeSpec::Http {
            url,
            headers,
            allowed_hosts,
            body,
            ..
        } => {
            *url = a;
            *headers = templates_of(&f.pairs);
            *allowed_hosts = b
                .split(',')
                .map(str::trim)
                .filter(|h| !h.is_empty())
                .map(str::to_owned)
                .collect();
            *body = optional(body.as_deref(), c);
        }
        NodeSpec::Agent {
            agent_id,
            prompt,
            model,
            ..
        } => {
            *agent_id = a;
            *prompt = b;
            *model = if c == model.as_deref().unwrap_or_default() {
                model.clone()
            } else if c.trim().is_empty() {
                None
            } else {
                Some(c)
            };
        }
        NodeSpec::Condition { left, op, right } => {
            *left = a;
            // `exists` takes no right operand (`node-forms.tsx`); the others keep what they had
            // until the field changes.
            *right = if *op == ConditionOp::Exists {
                None
            } else if b == right.as_deref().unwrap_or_default() {
                right.clone()
            } else {
                Some(b)
            };
        }
        NodeSpec::Fail { message } => *message = a,
        NodeSpec::ForEach {
            items,
            max_iterations,
        } => {
            *items = a;
            *max_iterations = num(&b, 1.0, *max_iterations);
        }
        NodeSpec::Wait { duration_ms } => *duration_ms = num(&a, 1000.0, *duration_ms),
        NodeSpec::Approval {
            message,
            timeout_ms,
        } => {
            *message = a;
            *timeout_ms = num(&b, 3_600_000.0, *timeout_ms);
        }
        NodeSpec::McpTool {
            server_id, tool, ..
        } => {
            *server_id = a;
            *tool = b;
        }
        NodeSpec::Transform { fields } => {
            *fields = templates_of(&f.pairs);
        }
        NodeSpec::Merge { .. } => {}
    }
    spec
}

/// An optional text field read back: the old value while the text still shows it (so
/// `null` and `""` both survive an untouched field), else the text, `None` when empty.
fn optional(old: Option<&str>, text: String) -> Option<String> {
    if text == old.unwrap_or_default() {
        old.map(str::to_owned)
    } else {
        (!text.is_empty()).then_some(text)
    }
}

/// The trigger kinds the trigger inspector switches between.
pub fn trigger_of(kind: &str) -> Trigger {
    match kind {
        "every" => Trigger::Schedule {
            schedule: Schedule::Every {
                every_ms: 3_600_000,
                anchor_ms: 0,
            },
        },
        "cron" => Trigger::Schedule {
            schedule: Schedule::Cron {
                expr: "0 9 * * 1-5".to_owned(),
                timezone: "UTC".to_owned(),
            },
        },
        _ => Trigger::Manual,
    }
}

/// A fresh "Once" schedule: the start of this minute, plus one hour (`newSchedule('at')`).
pub fn trigger_at(now_ms: f64) -> Trigger {
    let now = (now_ms as i64).div_euclid(60_000) * 60_000;
    Trigger::Schedule {
        schedule: Schedule::At {
            at: now + 3_600_000,
        },
    }
}

pub fn set_method(spec: &mut NodeSpec, to: HttpMethod) {
    if let NodeSpec::Http { method, .. } = spec {
        *method = to;
    }
}

/// `exists` takes no right operand; the others need one (`node-forms.tsx`).
pub fn set_op(spec: &mut NodeSpec, to: ConditionOp) {
    if let NodeSpec::Condition { op, right, .. } = spec {
        *op = to;
        *right = if to == ConditionOp::Exists {
            None
        } else {
            Some(right.take().unwrap_or_default())
        };
    }
}

pub fn set_mode(spec: &mut NodeSpec, to: MergeMode) {
    if let NodeSpec::Merge { mode } = spec {
        *mode = to;
    }
}

/// Human label for a [`ConditionOp`] choice (`CONDITION_OPS` in `node-forms.tsx`).
pub fn condition_op_label(op: ConditionOp) -> &'static str {
    match op {
        ConditionOp::Eq => "equals",
        ConditionOp::Ne => "does not equal",
        ConditionOp::Contains => "contains",
        ConditionOp::Gt => "is greater than",
        ConditionOp::Lt => "is less than",
        ConditionOp::Exists => "exists",
    }
}

/// Empty or duplicate names across a `NamedTemplates` list (`nameErrors` in `checks.ts`).
pub fn name_errors(pairs: &[(TextEdit, TextEdit)]) -> Vec<Option<String>> {
    pairs
        .iter()
        .enumerate()
        .map(|(index, (name, _))| {
            let trimmed = name.text.trim();
            if trimmed.is_empty() {
                return Some("Needs a name".to_owned());
            }
            pairs[..index]
                .iter()
                .any(|(earlier, _)| earlier.text.trim() == trimmed)
                .then(|| format!("{trimmed} is already used"))
        })
        .collect()
}

pub fn add_pair(spec: &mut NodeSpec) {
    let empty = NamedTemplate {
        name: String::new(),
        value: String::new(),
    };
    match spec {
        NodeSpec::Transform { fields } => fields.push(empty),
        NodeSpec::Http { headers, .. } => headers.push(empty),
        _ => {}
    }
}

pub fn remove_pair(spec: &mut NodeSpec, index: usize) {
    let remove = |items: &mut Vec<NamedTemplate>| {
        if index < items.len() {
            items.remove(index);
        }
    };
    match spec {
        NodeSpec::Transform { fields } => remove(fields),
        NodeSpec::Http { headers, .. } => remove(headers),
        _ => {}
    }
}

impl crate::State {
    /// A choice the inspector makes at once (a method, an operator, a trigger kind, or pair add/remove).
    pub fn automation_set_spec(&mut self, id: &str, change: impl FnOnce(&mut NodeSpec)) {
        self.automation_commit_fields();
        let Some(node) = self
            .session.automations
            .editor
            .as_ref()
            .and_then(|e| e.draft.doc.graph.node(id))
        else {
            return;
        };
        let mut spec = node.spec.clone();
        change(&mut spec);
        if spec != node.spec {
            let id = id.to_owned();
            if self.edit_apply(
                vec![model::automations::Op::UpdateNode {
                    id: id.clone(),
                    label: None,
                    spec: Some(spec),
                }],
                model::automations::draft::LayoutPatch::new(),
            ) {
                if let Some(editor) = self.session.automations.editor.as_mut()
                    && editor.inspected.as_deref() == Some(id.as_str())
                {
                    editor.fields = fields_of(&editor.draft, &id);
                }
                self.sync_inspected_schema_json(&id);
            }
        }
    }

    pub fn automation_toggle_menu(&mut self, id: &'static str) {
        let Some(editor) = self.session.automations.editor.as_mut() else {
            return;
        };
        editor.menu = if editor.menu == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    pub fn automation_close_menu(&mut self) {
        if let Some(editor) = self.session.automations.editor.as_mut() {
            editor.menu = None;
        }
    }

    pub fn automation_set_trigger(&mut self, trigger: Trigger) {
        let same = self
            .session.automations
            .editor
            .as_ref()
            .is_none_or(|e| e.draft.doc.trigger == trigger);
        if !same
            && self.edit_apply(
                vec![model::automations::Op::SetTrigger { trigger }],
                model::automations::draft::LayoutPatch::new(),
            )
        {
            self.automation_inspect(Some(TRIGGER.to_owned()));
        }
    }
}

