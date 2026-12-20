//! Minimal hiring and role editing, using the same installed agent list as new chat.
use crate::State;
use rune::{El, col, row, text};
use theme::Tokens;
use ui::overlay::{Dialog, DialogKind, FieldMenu, Sheet, SheetSide};
use ui::type_::sans;
use ui::{Button, ButtonVariant, Input, Textarea};

pub fn layer(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if let Some(e) = &s.crew_ui.editor {
        let locked = e.saving || s.crew.read_only;
        let role_locked = e.role_locked
            || e.id
                .as_ref()
                .is_some_and(|id| s.crew.truncated_roles.contains(id));
        let label = |title: &str| {
            text(title.to_owned())
                .font(sans(if phone { 15.0 } else { 14.0 }, 500.0, 20.0))
                .color(t.colors.foreground)
        };
        let mut body = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .max_h(if phone { 480.0 } else { 700.0 })
            .gap(8.0)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(label("Name"))
            .child(
                Input::new(&e.name)
                    .label("Name")
                    .coarse(phone)
                    .disabled(locked)
                    .build(t)
                    .key("crew-hire-name")
                    .on_edit_menu(|s: &mut State| {
                        &mut s.crew_ui.editor.as_mut().expect("open editor").name
                    })
                    .on_input_key(|s: &mut State, key, _| {
                        if key.key == rune::Key::Enter {
                            s.save_crew_member(false);
                            true
                        } else {
                            false
                        }
                    }),
            )
            .child(label("Title"))
            .child(
                Input::new(&e.title)
                    .label("Title")
                    .coarse(phone)
                    .disabled(locked)
                    .build(t)
                    .key("crew-hire-title")
                    .on_edit_menu(|s: &mut State| {
                        &mut s.crew_ui.editor.as_mut().expect("open editor").title
                    })
                    .on_input_key(|s: &mut State, key, _| {
                        if key.key == rune::Key::Enter {
                            s.save_crew_member(false);
                            true
                        } else {
                            false
                        }
                    }),
            )
            .child(label("Agent"));
        if s.session.composer.agents.is_empty() {
            body = body.child(
                text("No agents available. Add an agent in Code, then return to hire.")
                    .font(sans(16.0, 400.0, 24.0))
                    .color(t.colors.muted_foreground)
                    .wrap(),
            );
        }
        for agent in &s.session.composer.agents {
            let id = agent.id.clone();
            let mut choice = Button::new(&agent.name)
                .variant(ButtonVariant::Ghost)
                .disabled(locked)
                .build(t)
                .min_h(44.0)
                .key(format!("crew-hire-agent-{id}"));
            if e.agent == id {
                choice = choice.fill(t.colors.foreground.alpha(0.10));
            }
            body = body.child(choice.on_press(move |s: &mut State| {
                if let Some(e) = &mut s.crew_ui.editor {
                    e.agent = id.clone();
                }
            }));
        }
        body = body
            .child(label("Model (optional)"))
            .child(
                Input::new(&e.model)
                    .label("Model (optional)")
                    .placeholder("Agent default")
                    .coarse(phone)
                    .disabled(locked)
                    .build(t)
                    .key("crew-hire-model")
                    .on_edit_menu(|s: &mut State| {
                        &mut s.crew_ui.editor.as_mut().expect("open editor").model
                    })
                    .on_input_key(|s: &mut State, key, _| {
                        if key.key == rune::Key::Enter {
                            s.save_crew_member(false);
                            true
                        } else {
                            false
                        }
                    }),
            )
            .child(label("Role"));
        if role_locked {
            body = body.child(
                text(super::members::ROLE_TOO_LONG)
                    .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                    .color(t.colors.muted_foreground)
                    .wrap()
                    .key("crew-hire-role-locked"),
            );
        }
        body = body.child(
            Textarea::new(&e.role)
                .label("Role")
                .rows(6)
                .coarse(phone)
                .disabled(locked || role_locked)
                .build(t)
                .key("crew-hire-role")
                .on_edit_menu(|s: &mut State| {
                    &mut s.crew_ui.editor.as_mut().expect("open editor").role
                })
                .on_input_key(|s: &mut State, key, _| {
                    if key.key == rune::Key::Enter && (key.mods.ctrl || key.mods.cmd) {
                        s.save_crew_member(false);
                        return true;
                    }
                    false
                }),
        );
        if let Some(error) = &e.error {
            body = body.child(
                text(error.clone())
                    .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                    .color(t.colors.destructive)
                    .wrap()
                    .role("alert"),
            );
        }
        if let Some(id) = &e.suggestion {
            body = body.child(
                Button::new(format!("Retry as {id}"))
                    .variant(ButtonVariant::Outline)
                    .disabled(locked)
                    .build(t)
                    .key("crew-hire-retry-id")
                    .on_press(|s: &mut State| s.save_crew_member(true)),
            );
        }
        let footer = row()
            .w_full()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .disabled(e.saving)
                    .build(t)
                    .min_h(44.0)
                    .on_press(|s: &mut State| s.crew_ui.editor = None),
            )
            .child(
                Button::new(if e.saving {
                    "Saving…"
                } else if e.id.is_some() {
                    "Save changes"
                } else {
                    "Hire teammate"
                })
                .disabled(locked)
                .build(t)
                .min_h(44.0)
                .key("crew-hire-save")
                .on_press(|s: &mut State| s.save_crew_member(false)),
            );
        Sheet::new(
            "crew-hire",
            if e.id.is_some() {
                "Edit teammate"
            } else {
                "Hire a teammate"
            },
        )
        .side(if phone {
            SheetSide::Bottom
        } else {
            SheetSide::Right
        })
        .child(body)
        .footer(footer)
        .open(true)
        .on_close(|s: &mut State| {
            if !s.crew_ui.editor.as_ref().is_some_and(|e| e.saving) {
                s.crew_ui.editor = None;
            }
        })
        .build(t, layer);
    }
    if let Some(id) = &s.crew_ui.let_go {
        let name = s
            .crew
            .members
            .iter()
            .find(|m| &m.id == id)
            .map_or(id.as_str(), |m| m.name.as_str());
        Dialog::new("crew-let-go", format!("Let {name} go?"))
            .kind(DialogKind::Alert)
            .child(
                text("Their home will be parked. Their existing chat is kept.")
                    .font(sans(16.0, 400.0, 24.0))
                    .color(t.colors.muted_foreground)
                    .wrap(),
            )
            .footer(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .build(t)
                    .min_h(44.0)
                    .on_press(|s: &mut State| s.crew_ui.let_go = None),
            )
            .footer(
                Button::new("Let go")
                    .variant(ButtonVariant::Destructive)
                    .disabled(s.crew.read_only || s.crew_ui.mutation_pending)
                    .build(t)
                    .min_h(44.0)
                    .key("crew-let-go-confirm")
                    .on_press(|s: &mut State| s.let_go_crew_member()),
            )
            .open(true)
            .on_close(|s: &mut State| s.crew_ui.let_go = None)
            .build(t, layer);
    }
}
