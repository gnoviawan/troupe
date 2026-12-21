//! The agent step's Output schema section (`OutputSchemaSection` in `AgentForm.tsx`).

use ui::overlay::FieldMenu as _;
use model::automations::output_schema::{self, SchemaField};
use model::automations::{NodeSpec, TRIGGER};
use rune::{El, col, row, text};
use serde_json::{Map, Value};
use theme::Tokens;
use ui::overlay::Select;
use ui::type_::{TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;
use crate::automation_editor::EditorUi;

/// Collapsed row, and the kind select plus fields when it is open.
pub fn section(t: &'static Tokens, ed: &EditorUi, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let schema = schema_of(ed);
    let kind = output_schema::schema_kind(&schema);
    let mut body = col()
        .w_full()
        .gap(8.0)
        .child(header(t, ed.schema_open, kind));
    if ed.schema_open {
        let index = output_schema::KINDS
            .iter()
            .position(|name| *name == kind)
            .unwrap_or(0);
        body = body.child(
            Select::new("automation-schema-kind", &output_schema::KINDS)
                .value(Some(index))
                .label("Kind")
                .width(296.0)
                .open(ed.menu == Some("automation-schema-kind"))
                .on_open(|s: &mut State| s.automation_toggle_menu("automation-schema-kind"))
                .on_pick(|s: &mut State, index| {
                    s.automation_close_menu();
                    let kind = output_schema::KINDS[index];
                    s.automation_set_spec(&inspected(s), |spec| {
                        if let NodeSpec::Agent { output_schema, .. } = spec {
                            let description = output_schema
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            *output_schema = output_schema::of_kind(kind, description.as_deref());
                        }
                    });
                })
                .on_close(|s: &mut State| s.automation_close_menu())
                .build(t, layer),
        );
        if kind == "object" {
            body = body.child(fields(t, &output_schema::schema_fields(&schema)));
        }
        if let Some(problem) =
            output_schema::output_schema_error(&parse_or_keep(&ed.step.schema_json.text, &schema))
        {
            body = body.child(text(problem).font(TEXT_XS).color(c.destructive));
        }
        body = body.child(
            Input::new(&ed.step.schema_json)
                .label("Output schema JSON")
                .build(t)
                .key("automation-schema-json")
                .on_edit_menu(|s: &mut State| {
                    &mut s
                        .session.automations
                        .editor
                        .as_mut()
                        .expect("editor")
                        .step
                        .schema_json
                })
                .on_submit(|s: &mut State, _| s.automation_commit_fields()),
        );
    }
    body
}

fn header(t: &Tokens, _open: bool, kind: &str) -> El {
    row()
        .key("automation-schema-toggle")
        .role("button")
        .label("Output schema")
        .w_full()
        .h(28.0)
        .radius(6.0)
        .items_center()
        .justify_between()
        .hover(t.colors.foreground.alpha(0.03))
        .press(t.colors.foreground.alpha(0.06))
        .on_press(|s: &mut State| {
            if let Some(editor) = s.session.automations.editor.as_mut() {
                editor.schema_open = !editor.schema_open;
            }
        })
        .child(
            text("Output schema".to_owned())
                .font(TEXT_SM)
                .color(t.colors.secondary_foreground),
        )
        .child(
            text(format!("kind: {kind}"))
                .font(TEXT_XS)
                .color(t.colors.muted_foreground),
        )
}

fn fields(t: &Tokens, fields: &[SchemaField]) -> El {
    let mut col = col().w_full().gap(4.0).child(
        text("Fields".to_owned())
            .font(TEXT_XS_MEDIUM)
            .color(t.colors.foreground),
    );
    for field in fields {
        let mark = if field.required {
            "Required"
        } else {
            "Optional"
        };
        col = col.child(
            text(format!(
                "{} · {} · {mark}",
                field.name,
                output_schema::schema_kind(&field.schema)
            ))
            .font(TEXT_XS)
            .color(t.colors.foreground),
        );
    }
    col.child(
        Button::new("Add field")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .build(t)
            .key("automation-schema-add-field")
            .on_press(|s: &mut State| {
                s.automation_set_spec(&inspected(s), |spec| {
                    if let NodeSpec::Agent { output_schema, .. } = spec {
                        add_field(output_schema);
                    }
                });
            }),
    )
}

fn add_field(schema: &mut Value) {
    let fields = output_schema::schema_fields(schema);
    let name = output_schema::fresh_field_name(&fields);
    let mut next = fields;
    next.push(SchemaField {
        name,
        schema: output_schema::of_kind("string", None),
        required: true,
    });
    let mut properties = Map::new();
    let mut required = Vec::new();
    for field in &next {
        properties.insert(field.name.clone(), field.schema.clone());
        if field.required {
            required.push(Value::String(field.name.clone()));
        }
    }
    if let Some(object) = schema.as_object_mut() {
        object.insert("properties".into(), Value::Object(properties));
        if required.is_empty() {
            object.remove("required");
        } else {
            object.insert("required".into(), Value::Array(required));
        }
    }
}

fn schema_of(ed: &EditorUi) -> Value {
    ed.draft
        .doc
        .graph
        .node(ed.inspected.as_deref().unwrap_or(""))
        .and_then(|node| match &node.spec {
            NodeSpec::Agent { output_schema, .. } => Some(output_schema.clone()),
            _ => None,
        })
        .unwrap_or_else(|| output_schema::of_kind("string", None))
}

fn parse_or_keep(text: &str, current: &Value) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| current.clone())
}

fn inspected(s: &State) -> String {
    s.session.automations
        .editor
        .as_ref()
        .and_then(|editor| editor.inspected.clone())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| TRIGGER.to_owned())
}

/// Writes a valid JSON edit onto the agent schema. An invalid edit keeps the stored schema.
pub fn apply_json(output_schema: &mut Value, text: &str) {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return;
    };
    if output_schema::output_schema_error(&value).is_none() {
        *output_schema = value;
    }
}
