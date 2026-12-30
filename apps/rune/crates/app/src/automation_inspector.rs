//! The inspector (`TriggerInspector.tsx`, `NodeInspector.tsx` and the kind forms in
//! `node-forms.tsx`, `AgentForm.tsx`, `McpToolForm.tsx`): a card's name and its kind's fields,
//! the choices that change a spec at once, Apply, Delete step and Close.

use ui::overlay::FieldMenu as _;
use model::automations::kinds;
use model::automations::{
    ConditionOp, HttpMethod, MergeMode, NodeSpec, Schedule, TRIGGER, Trigger,
};
use rune::{El, Tx, col, row, text, text_input};
use theme::Tokens;
use troupe_flow::canvas::Selection;
use ui::automations::glyph;
use ui::overlay::Select;
use ui::type_::{TEXT_SM, TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant, Input};

use crate::State;
use crate::automation_editor::EditorUi;
use crate::automation_fields::{
    add_pair, condition_op_label, name_errors, remove_pair, set_method, set_mode, set_op,
    trigger_of,
};

fn field(
    t: &Tokens,
    label: &str,
    edit: &rune::TextEdit,
    key: &str,
    lens: fn(&mut State) -> &mut rune::TextEdit,
) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(label.to_owned())
                .font(TEXT_XS_MEDIUM)
                .color(t.colors.muted_foreground),
        )
        .child(
            Input::new(edit)
                .label(label.to_owned())
                .build(t)
                .key(key.to_owned())
                .on_edit_menu(lens)
                .on_submit(|s: &mut State, _tx: &mut Tx| s.automation_commit_fields()),
        )
}

fn area(
    t: &Tokens,
    label: &str,
    edit: &rune::TextEdit,
    key: &str,
    lens: fn(&mut State) -> &mut rune::TextEdit,
) -> El {
    let c = &t.colors;
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(label.to_owned())
                .font(TEXT_XS_MEDIUM)
                .color(c.muted_foreground),
        )
        .child(
            text_input(edit, TEXT_SM)
                .key(key.to_owned())
                .label(label.to_owned())
                .w_full()
                .min_h(80.0)
                .padding(8.0)
                .radius(6.0)
                .border(1.0, c.field_border)
                .color(c.foreground)
                .on_edit_menu(lens),
        )
}

fn fields(s: &mut State) -> &mut crate::automation_fields::Fields {
    &mut s
        .session.automations
        .editor
        .as_mut()
        .expect("the editor is open")
        .fields
}
fn lens_label(s: &mut State) -> &mut rune::TextEdit {
    &mut fields(s).label
}
fn lens_a(s: &mut State) -> &mut rune::TextEdit {
    &mut fields(s).a
}
fn lens_b(s: &mut State) -> &mut rune::TextEdit {
    &mut fields(s).b
}
fn lens_c(s: &mut State) -> &mut rune::TextEdit {
    &mut fields(s).c
}

/// A labeled select (`ChoiceField`). `key` is also the open-menu id.
fn kind_select(
    t: &'static Tokens,
    layer: &mut Vec<El>,
    ed: &EditorUi,
    phone: bool,
    key: &'static str,
    label: &str,
    options: &[&str],
    value: usize,
    pick: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    let c = &t.colors;
    // The closed control's accessible name is the current option. The mirror
    // folds a select's value into that name, and the parity step clicks it.
    // The caption above the control stays the field name (`Runs`, `Schedule`).
    let select = Select::new(key, options)
        .value(Some(value))
        .label(options[value])
        .width(if phone { 280.0 } else { 296.0 })
        .wrap_options(true)
        .touch(phone)
        .open(ed.menu == Some(key))
        .on_open(move |s: &mut State| s.automation_toggle_menu(key))
        .on_pick(move |s: &mut State, index| {
            s.automation_close_menu();
            pick(s, index);
        })
        .on_close(|s: &mut State| s.automation_close_menu())
        .build(t, layer);
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(label.to_owned())
                .font(TEXT_XS_MEDIUM)
                .color(c.muted_foreground),
        )
        .child(select)
}

/// A row of choices; the chosen one is the keycap.
fn choices<T: Copy + PartialEq + 'static>(
    t: &Tokens,
    key: &str,
    items: &[(T, &str)],
    chosen: T,
    pick: fn(&mut State, T),
) -> El {
    let c = &t.colors;
    row()
        .w_full()
        .gap(4.0)
        .flex_wrap()
        .children(items.iter().map(|(value, label)| {
            let value = *value;
            row()
                .key(format!("{key}-{label}"))
                .role("button")
                .label((*label).to_owned())
                .h(28.0)
                .px(10.0)
                .radius(6.0)
                .items_center()
                .border(1.0, c.border)
                .fill(if value == chosen {
                    c.keycap_fill
                } else {
                    c.background
                })
                .hover(c.foreground.alpha(0.03))
                .press(c.foreground.alpha(0.06))
                .child(text((*label).to_owned()).font(TEXT_XS).color(c.foreground))
                .on_press(move |s: &mut State| pick(s, value))
        }))
}

fn inspected_id(s: &State) -> String {
    s.session.automations
        .editor
        .as_ref()
        .and_then(|e| e.inspected.clone())
        .unwrap_or_default()
}

fn named_templates(
    t: &'static Tokens,
    prefix: &str,
    label: &str,
    noun: &str,
    help: Option<&str>,
    pairs: &[(rune::TextEdit, rune::TextEdit)],
    saving: bool,
) -> El {
    let c = &t.colors;
    let noun_lower = noun.to_ascii_lowercase();
    let errors = name_errors(pairs);
    let mut section = col()
        .key(prefix.to_owned())
        .w_full()
        .gap(8.0)
        .child(
            text(label.to_owned())
                .font(TEXT_XS_MEDIUM)
                .color(c.muted_foreground),
        );
    for (index, (name_edit, value_edit)) in pairs.iter().enumerate() {
        let name_label = format!("{noun} {} name", index + 1);
        let value_label = format!("{noun} {} value", index + 1);
        let remove_target = if name_edit.text.trim().is_empty() {
            (index + 1).to_string()
        } else {
            name_edit.text.trim().to_owned()
        };
        let remove_label = format!("Remove {noun_lower} {remove_target}");
        let name_input = Input::new(name_edit)
            .label(name_label)
            .placeholder("Name")
            .build(t)
            .key(format!("{prefix}-{index}-name"))
            .grow(1.0)
            .min_w(0.0)
            .on_edit_menu(move |s: &mut State| &mut fields(s).pairs[index].0)
            .on_submit(|s: &mut State, _tx: &mut Tx| s.automation_commit_fields());
        let remove_btn = Button::icon_only(glyph("X"), remove_label, ButtonSize::IconSm)
            .variant(ButtonVariant::Ghost)
            .disabled(saving)
            .build(t)
            .key(format!("{prefix}-{index}-remove"))
            .on_press(move |s: &mut State| {
                let id = inspected_id(s);
                s.automation_set_spec(&id, |spec| remove_pair(spec, index));
            });
        let value_input = Input::new(value_edit)
            .label(value_label)
            .build(t)
            .key(format!("{prefix}-{index}-value"))
            .on_edit_menu(move |s: &mut State| &mut fields(s).pairs[index].1)
            .on_submit(|s: &mut State, _tx: &mut Tx| s.automation_commit_fields());
        let mut card = col()
            .key(format!("{prefix}-{index}"))
            .w_full()
            .gap(6.0)
            .padding(8.0)
            .radius(8.0)
            .border(1.0, c.border)
            .child(row().w_full().gap(6.0).items_center().child(name_input).child(remove_btn));
        if let Some(err) = &errors[index] {
            card = card.child(text(err.clone()).font(TEXT_XS).color(c.destructive));
        }
        card = card.child(value_input);
        section = section.child(card);
    }
    if let Some(help) = help {
        section = section.child(text(help.to_owned()).font(TEXT_XS).color(c.muted_foreground));
    }
    let add = Button::new(format!("Add {noun_lower}"))
        .icon(glyph("Plus"))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .disabled(saving)
        .build(t)
        .key(format!("{prefix}-add"))
        .on_press(|s: &mut State| {
            let id = inspected_id(s);
            s.automation_set_spec(&id, add_pair);
        });
    section.child(row().w_full().child(add))
}

pub(crate) fn inspector(
    s: &State,
    t: &'static Tokens,
    ed: &EditorUi,
    phone: bool,
    layer: &mut Vec<El>,
) -> Option<El> {
    let c = &t.colors;
    let id = ed.inspected.as_deref()?;
    let f = &ed.fields;
    let issues: Vec<&model::automations::Issue> = ed
        .draft
        .issues
        .iter()
        .filter(|i| i.node_id.as_deref() == if id == TRIGGER { None } else { Some(id) })
        .collect();
    let (title, step_label, mut body) = if id == TRIGGER {
        let kind = match &ed.draft.doc.trigger {
            Trigger::Manual => "manual",
            Trigger::Schedule {
                schedule: Schedule::Every { .. },
            } => "every",
            Trigger::Schedule {
                schedule: Schedule::Cron { .. },
            } => "cron",
            Trigger::Schedule {
                schedule: Schedule::At { .. },
            } => "at",
        };
        let runs = if kind == "manual" {
            "manual"
        } else {
            "schedule"
        };
        let mut body = col().w_full().gap(12.0).child(kind_select(
            t,
            layer,
            ed,
            phone,
            "automation-runs",
            "Runs",
            &["When you run it", "On a schedule"],
            if runs == "manual" { 0 } else { 1 },
            |s, index| {
                let current = crate::automation_schedule::open_kind(s);
                if index == 0 {
                    if current != "manual" {
                        s.automation_set_trigger(Trigger::Manual);
                    }
                } else if current == "manual" {
                    s.automation_set_trigger(trigger_of("cron"));
                }
            },
        ));
        if kind != "manual" {
            let schedule_index = match kind {
                "every" => 1,
                "at" => 2,
                _ => 0,
            };
            body = body.child(kind_select(
                t,
                layer,
                ed,
                phone,
                "automation-schedule",
                "Schedule",
                &["Cron", "Every interval", "Once"],
                schedule_index,
                |s, index| {
                    let picked = ["cron", "every", "at"][index];
                    if crate::automation_schedule::open_kind(s) == picked {
                        return;
                    }
                    let trigger = if picked == "at" {
                        crate::automation_fields::trigger_at(crate::editor_host::epoch_ms())
                    } else {
                        trigger_of(picked)
                    };
                    s.automation_set_trigger(trigger);
                },
            ));
        }
        match kind {
            "every" => {
                body = body
                    .child(field(
                        t,
                        "Every (minutes)",
                        &f.a,
                        "automation-field-a",
                        lens_a,
                    ))
                    .child(crate::automation_schedule::next_runs(
                        t,
                        &ed.draft.doc.trigger,
                        f,
                        &ed.runs_preview,
                    ))
            }
            "cron" => {
                body = body
                    .child(field(
                        t,
                        "Cron expression",
                        &f.a,
                        "automation-field-a",
                        lens_a,
                    ))
                    .child(field(t, "Time zone", &f.b, "automation-field-b", lens_b))
                    .child(crate::automation_schedule::next_runs(
                        t,
                        &ed.draft.doc.trigger,
                        f,
                        &ed.runs_preview,
                    ))
            }
            "at" => {
                body = body
                    .child(crate::automation_schedule::run_at(
                        t,
                        &ed.draft.doc.trigger,
                        ed.menu == Some("automation-run-at"),
                        phone,
                        layer,
                    ))
                    .child(crate::automation_schedule::next_runs(
                        t,
                        &ed.draft.doc.trigger,
                        f,
                        &ed.runs_preview,
                    ))
            }
            _ => {
                body = body.child(
                    text("Runs when you press Run now.")
                        .font(TEXT_XS)
                        .color(c.muted_foreground),
                )
            }
        }
        ("Trigger".to_owned(), None, body)
    } else {
        let node = ed.draft.doc.graph.node(id)?;
        let mut body = col().w_full().gap(12.0).child(field(
            t,
            "Name",
            &f.label,
            "automation-field-label",
            lens_label,
        ));
        body = match &node.spec {
            NodeSpec::Http { method, .. } => body
                .child(choices(
                    t,
                    "automation-method",
                    &HttpMethod::ALL.map(|m| (m, m.as_str())),
                    *method,
                    |s, m| {
                        let id = inspected_id(s);
                        s.automation_set_spec(&id, |spec| set_method(spec, m));
                    },
                ))
                .child(field(t, "URL", &f.a, "automation-field-a", lens_a))
                .child(crate::automation_templates::url_suggestions(
                    t,
                    &ed.draft.doc.graph,
                    id,
                    &f.a,
                ))
                .child(field(
                    t,
                    "Allowed hosts",
                    &f.b,
                    "automation-field-b",
                    lens_b,
                ))
                .child(named_templates(
                    t,
                    "automation-headers",
                    "Headers",
                    "Header",
                    None,
                    &f.pairs,
                    ed.saving,
                ))
                .child(area(t, "Body", &f.c, "automation-field-c", lens_c)),
            NodeSpec::Agent { agent_id, model, .. } => body
                .child(crate::automation_agents::pickers(s, t, ed, phone, layer, agent_id, model.as_deref()))
                .child(area(t, "Prompt", &f.b, "automation-field-b", lens_b))
                .child(crate::automation_templates::prompt_help(
                    t,
                    &ed.draft.doc.graph,
                    id,
                    &f.b,
                )),
            NodeSpec::Condition { op, .. } => {
                let mut cond = body
                    .child(field(t, "Value", &f.a, "automation-field-a", lens_a))
                    .child(
                        col()
                            .w_full()
                            .gap(4.0)
                            .child(
                                text("Check")
                                    .font(TEXT_XS_MEDIUM)
                                    .color(c.muted_foreground),
                            )
                            .child(choices(
                                t,
                                "automation-op",
                                &ConditionOp::ALL.map(|o| (o, condition_op_label(o))),
                                *op,
                                |s, o| {
                                    let id = inspected_id(s);
                                    s.automation_set_spec(&id, |spec| set_op(spec, o));
                                },
                            )),
                    );
                if *op != ConditionOp::Exists {
                    cond = cond.child(field(
                        t,
                        "Compared with",
                        &f.b,
                        "automation-field-b",
                        lens_b,
                    ));
                }
                cond
            }
            NodeSpec::Fail { .. } => {
                body.child(field(t, "Message", &f.a, "automation-field-a", lens_a))
            }
            NodeSpec::ForEach { .. } => body
                .child(field(t, "Items", &f.a, "automation-field-a", lens_a))
                .child(field(
                    t,
                    "Max iterations",
                    &f.b,
                    "automation-field-b",
                    lens_b,
                )),
            NodeSpec::Merge { mode } => body.child(choices(
                t,
                "automation-merge",
                &[
                    (MergeMode::Any, "Any branch"),
                    (MergeMode::All, "Every branch"),
                ],
                *mode,
                |s, m| {
                    let id = inspected_id(s);
                    s.automation_set_spec(&id, |spec| set_mode(spec, m));
                },
            )),
            NodeSpec::Wait { .. } => body.child(field(
                t,
                "Wait (seconds)",
                &f.a,
                "automation-field-a",
                lens_a,
            )),
            NodeSpec::Approval { .. } => body
                .child(area(t, "Message", &f.a, "automation-field-a", lens_a))
                .child(field(
                    t,
                    "Times out after (hours)",
                    &f.b,
                    "automation-field-b",
                    lens_b,
                )),
            NodeSpec::McpTool { .. } => body
                .child(field(t, "Server", &f.a, "automation-field-a", lens_a))
                .child(field(t, "Tool", &f.b, "automation-field-b", lens_b)),
            NodeSpec::Transform { .. } => body.child(named_templates(
                t,
                "automation-transform",
                "Fields",
                "Field",
                Some("Each field becomes a key of this step's output."),
                &f.pairs,
                ed.saving,
            )),
        };
        let schema = match &node.spec {
            NodeSpec::McpTool {
                server_id, tool, ..
            } => crate::automation_step_fields::tool_input_schema(
                &s.session.chat.acp.mcp_tools,
                server_id,
                tool,
            ),
            _ => None,
        };
        body = crate::automation_step_fields::after_kind(
            t,
            &ed.step,
            ed.saving,
            &node.spec,
            schema.as_ref(),
            layer,
            ed,
            body,
        );
        body = body.child(
            Button::new("Apply")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .disabled(ed.saving)
                .build(t)
                .key("automation-inspector-apply")
                .on_press(|s: &mut State| s.automation_commit_fields()),
        );
        (
            format!("{} · {}", node.label, kinds::label(node.spec.kind())),
            Some(node.label.clone()),
            body,
        )
    };
    if let Some(step_name) = step_label {
        let mut issue_box = col()
            .w_full()
            .pt(8.0)
            .gap(6.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text("Issues on this step").font(TEXT_XS).color(c.muted_foreground))
                    .child(text(issues.len().to_string()).font(TEXT_XS).color(c.muted_foreground)),
            );
        if issues.is_empty() {
            issue_box = issue_box.child(
                text(format!("No issues on {step_name}."))
                    .font(TEXT_XS)
                    .color(c.muted_foreground),
            );
        } else {
            issue_box = issue_box.children(
                issues
                    .into_iter()
                    .map(|i| text(i.message.clone()).font(TEXT_XS).color(c.destructive)),
            );
        }
        body = body.child(issue_box);
    } else if issues.is_empty() {
        body = body.child(
            text("No issues on Trigger.")
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    } else {
        body = body.children(
            issues
                .into_iter()
                .map(|i| text(i.message.clone()).font(TEXT_XS).color(c.destructive)),
        );
    }
    let mut head = row().w_full().gap(4.0).items_center().child(
        text(title)
            .font(TEXT_SM_MEDIUM)
            .color(c.foreground)
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );
    if id != TRIGGER {
        head = head.child(
            Button::icon_only(glyph("Trash2"), "Delete step", ButtonSize::IconSm)
                .variant(ButtonVariant::Ghost)
                .disabled(ed.saving)
                .build(t)
                .key("automation-inspector-delete")
                .on_press(|s: &mut State| {
                    let id = inspected_id(s);
                    if let Some(editor) = s.session.automations.editor.as_mut() {
                        editor.flow.selection = Some(Selection::Card(id));
                    }
                    s.automation_delete_selected();
                }),
        );
    }
    head = head.child(
        Button::icon_only(
            glyph("X"),
            "Close",
            if phone {
                ButtonSize::Touch
            } else {
                ButtonSize::IconSm
            },
        )
        .variant(ButtonVariant::Ghost)
        .build(t)
        .key("automation-inspector-close")
        .on_press(|s: &mut State| {
            s.automation_commit_fields();
            s.automation_inspect(None);
        }),
    );
    Some(
        col()
            .key("automation-inspector")
            .role("region")
            .label("Inspector")
            .padding(12.0)
            .gap(12.0)
            .radius(12.0)
            .border(1.0, c.border)
            .fill(c.popover)
            .child(head)
            .child(
                ui::base::scroll_area::scroll_area(t, "automation-inspector-scroll", body)
                    .grow(1.0)
                    .min_h(0.0),
            ),
    )
}

#[cfg(test)]
#[path = "automation_inspector_tests.rs"]
mod tests;
