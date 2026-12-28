//! Hiring and job editing, using the same installed agent list as new chat.
use crate::State;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::overlay::{Dialog, FieldMenu, Menu, MenuItem, Sheet, SheetSide};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input, Textarea};

/// Overlay key of the "Runs on" agent menu.
pub const RUNS_MENU: &str = "crew-runs-on-menu";

/// Close the member editor and every popover its form can open.
pub(crate) fn close_editor(s: &mut State) {
    let closed = s.crew_ui.editor.take();
    if closed.is_some_and(|e| e.id.is_none() && e.in_code) {
        s.drop_hire_tab();
    }
    s.take_hire_back();
    s.close(RUNS_MENU);
    s.close(super::face_picker::FACE_POPOVER);
    s.close(super::code_hire_brain::ASK_MENU);
}

pub fn layer(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if let Some(e) = &s.crew_ui.editor
        && e.id.is_some()
    {
        let (body, footer) = form(s, t, phone);
        Sheet::new("crew-hire", "Edit job")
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
                    close_editor(s);
                }
            })
            .build(t, layer);
    }
    form_menus(s, t, phone, layer);
    if s.crew_ui.pause_all {
        Dialog::new("crew-pause-all", "Pause everyone")
            .child(
                text("Holiday, a busy day, or something looks wrong. You can still chat with anyone. Work resumes in 24 hours, or whenever you turn it back on.")
                    .font(sans(16.0, 400.0, 24.0))
                    .color(t.colors.muted_foreground)
                    .wrap(),
            )
            .footer(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .build(t)
                    .min_h(44.0)
                    .on_press(|s: &mut State| s.crew_ui.pause_all = false),
            )
            .footer(
                Button::new("Pause for 24 hours")
                    .disabled(s.crew.read_only || s.crew_ui.mutation_pending)
                    .build(t)
                    .min_h(44.0)
                    .on_press(|s: &mut State| s.set_crew_paused(true)),
            )
            .open(true)
            .on_close(|s: &mut State| s.crew_ui.pause_all = false)
            .build(t, layer);
    }
    super::about::let_go_dialog(s, t, layer);
}

/// What the open form hangs over itself: the agent menu and the face picker.
pub(super) fn form_menus(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if s.overlays.is_open(RUNS_MENU) {
        runs_menu(s, t, layer);
    }
    if s.crew_ui.editor.is_some() && s.overlays.is_open(super::face_picker::FACE_POPOVER) {
        super::face_picker::overlay(s, t, phone, layer);
    }
}

fn runs_menu(s: &State, t: &'static Tokens, layer: &mut Vec<El>) {
    let Some(e) = &s.crew_ui.editor else {
        return;
    };
    let recommended = super::members::recommended_agent(&s.session.composer.agents);
    let mut menu = Menu::new(RUNS_MENU)
        .name("Runs on")
        .width(320.0)
        .open(true)
        .on_close(|s: &mut State| s.close(RUNS_MENU));
    if s.session.composer.agents.is_empty() {
        menu = menu.item(MenuItem::new("No agents installed yet").disabled(true));
    }
    for agent in &s.session.composer.agents {
        let id = agent.id.clone();
        let mut item = MenuItem::new(format!("{} · Agent default", agent.name))
            .checked(agent.id == e.agent)
            .on_select(move |s: &mut State| {
                if let Some(e) = &mut s.crew_ui.editor
                    && !e.saving
                {
                    e.pick_agent(&id);
                }
                s.close(RUNS_MENU);
            });
        if recommended == Some(agent.id.as_str()) {
            item = item.badge("Recommended");
        }
        menu = menu.item(item);
    }
    menu.overlay(t, layer, "crew-runs-on");
}

/// A control under its name.
pub(super) fn field(t: &Tokens, title: &str, phone: bool, control: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(title.to_owned())
                .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 18.0))
                .color(t.colors.secondary_foreground),
        )
        .child(control)
}

pub(super) fn note(t: &Tokens, words: impl Into<String>, phone: bool) -> El {
    text(words.into())
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
        .color(t.colors.muted_foreground)
        .wrap()
}

fn open_editor(s: &State) -> &super::members::Editor {
    s.crew_ui.editor.as_ref().expect("open editor")
}

/// Nothing in the form may change: it is saving, or this device only looks.
pub(super) fn locked(s: &State) -> bool {
    open_editor(s).saving || s.crew.read_only
}

pub(super) fn name_input(s: &State, t: &'static Tokens, phone: bool) -> El {
    Input::new(&open_editor(s).name)
        .label("Name")
        .coarse(phone)
        .disabled(locked(s))
        .build(t)
        .key("crew-hire-name")
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.editor.as_mut().expect("open editor").name)
        .on_input_key(|s: &mut State, key, _| {
            if key.key == rune::Key::Enter {
                s.save_crew_member(false);
                true
            } else {
                false
            }
        })
}

/// `label` is the name it stands under: Crew's form says Title, Code's says Job.
pub(super) fn title_input(s: &State, t: &'static Tokens, label: &str, phone: bool) -> El {
    Input::new(&open_editor(s).title)
        .label(label)
        .coarse(phone)
        .disabled(locked(s))
        .build(t)
        .key("crew-hire-title")
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.editor.as_mut().expect("open editor").title)
}

pub(super) fn model_input(s: &State, t: &'static Tokens, phone: bool) -> El {
    Input::new(&open_editor(s).model)
        .label("Model")
        .placeholder("Agent default")
        .coarse(phone)
        .disabled(locked(s))
        .build(t)
        .key("crew-hire-model")
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.editor.as_mut().expect("open editor").model)
}

/// Preview | Markdown, over [`role_body`].
pub(super) fn role_switch(s: &State, t: &'static Tokens) -> El {
    ui::Segmented::new("Role view", &["Preview", "Markdown"], usize::from(!open_editor(s).preview)).build(
        t,
        "crew-hire-role-view",
        false,
        |s: &mut State, i| {
            if let Some(e) = &mut s.crew_ui.editor {
                e.preview = i == 0;
            }
        },
    )
}

/// The role as the teammate reads it, or its Markdown to edit, with what is wrong with it.
pub(super) fn role_body(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = open_editor(s);
    let mut out = col().w_full().gap(6.0);
    out = if e.preview {
        let hooks = crate::chat_view::hooks(s, None);
        out.child(
            col()
                .key("crew-hire-role-preview")
                .role("region")
                .label("Role preview")
                .w_full()
                .min_h(60.0)
                .child(ui::markdown::prose(t, "crew-hire-role-md", &e.role.text, false, &hooks)),
        )
    } else {
        out.child(role_input(s, t, phone))
    };
    if e.role_locked {
        out = out.child(
            text(super::members::ROLE_TOO_LONG)
                .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .wrap()
                .key("crew-hire-role-locked"),
        );
    }
    // The cap is far past any role a person writes, so the count shows only close to it.
    if e.role.text.len() * 10 >= model::crew::MAX_ROLE_BYTES * 9 {
        out = out.child(
            row().w_full().justify_end().child(
                text(model::crew::role_bytes_counter(&e.role.text))
                    .key("crew-hire-role-counter")
                    .font(sans(if phone { 13.0 } else { 11.0 }, 400.0, 16.0))
                    .color(if e.role.text.len() >= model::crew::MAX_ROLE_BYTES {
                        t.colors.warning
                    } else {
                        t.colors.muted_foreground
                    }),
            ),
        );
    }
    out
}

fn role_input(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = open_editor(s);
    Textarea::new(&e.role)
        .label("Role")
        .rows(3)
        .coarse(phone)
        .disabled(locked(s) || e.role_locked)
        .build(t)
        .key("crew-hire-role")
        .max_len(model::crew::MAX_ROLE_BYTES)
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.editor.as_mut().expect("open editor").role)
        .on_input_change(|s: &mut State, _| {
            if let Some(e) = &mut s.crew_ui.editor {
                e.clip_role();
            }
        })
        .on_input_key(|s: &mut State, key, _| {
            if key.key == rune::Key::Enter && (key.mods.ctrl || key.mods.cmd) {
                s.save_crew_member(false);
                return true;
            }
            false
        })
}

/// Whose sign-in the picked agent uses, or how to get an agent.
pub(super) fn runs_on_hint(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = open_editor(s);
    let agents = &s.session.composer.agents;
    match agents.iter().find(|a| a.id == e.agent) {
        Some(a) => note(
            t,
            format!("Uses {}'s sign-in on this computer. Any installed agent works too.", a.name),
            phone,
        ),
        None if agents.is_empty() => row().w_full().child(
            Button::new("Install an agent to get started")
                .variant(ButtonVariant::Secondary)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
                .build(t)
                .key("crew-hire-install-agent")
                .on_press(|s: &mut State| s.open_settings(Some(model::settings::agents::PAGE))),
        ),
        None => note(t, "Pick the agent this teammate runs on.", phone),
    }
}

/// What the host refused, and the id it offers instead.
pub(super) fn problems(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let e = open_editor(s);
    let error = e.error.as_ref().map(|error| {
        text(error.clone())
            .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
            .color(t.colors.destructive)
            .wrap()
            .role("alert")
    });
    let retry = e.suggestion.as_ref().map(|id| {
        Button::new(format!("Retry as {id}"))
            .variant(ButtonVariant::Outline)
            .disabled(locked(s))
            .build(t)
            .key("crew-hire-retry-id")
            .on_press(|s: &mut State| s.save_crew_member(true))
    });
    error.into_iter().chain(retry).collect()
}

pub(super) fn cancel_button(s: &State, t: &'static Tokens, variant: ButtonVariant, size: ButtonSize) -> El {
    Button::new("Cancel")
        .variant(variant)
        .size(size)
        .disabled(open_editor(s).saving)
        .build(t)
        .key("crew-hire-cancel")
        .on_press(close_editor)
}

pub(super) fn save_button(s: &State, t: &'static Tokens, size: ButtonSize) -> El {
    let e = open_editor(s);
    let name = e.name.text.trim();
    let words = if e.saving {
        "Saving…".to_owned()
    } else if e.id.is_some() {
        "Save changes".to_owned()
    } else if name.is_empty() {
        "Hire teammate".to_owned()
    } else {
        format!("Hire {name}")
    };
    Button::new(words)
        .size(size)
        .disabled(locked(s) || !s.crew.loaded)
        .build(t)
        .key("crew-hire-save")
        .on_press(|s: &mut State| s.save_crew_member(false))
}

pub(super) fn form(s: &State, t: &'static Tokens, phone: bool) -> (El, El) {
    let e = open_editor(s);
    let locked = locked(s);
    let name = e.name.text.trim();
    let shown = if name.is_empty() {
        "your teammate"
    } else {
        name
    };
    let role = col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text(format!("What {shown} will do"))
                        .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 18.0))
                        .color(t.colors.secondary_foreground)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(role_switch(s, t)),
        )
        .child(role_body(s, t, phone));
    let mut body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .child(super::face_picker::header(s, field(t, "Name", phone, name_input(s, t, phone))))
        .children(super::code_hire::copied(s, t, phone))
        .child(role)
        .child(field(t, "Runs on", phone, runs_on(s, t, phone, locked)).child(runs_on_hint(s, t, phone)));
    if e.in_code {
        body = body.children(super::code_hire_brain::fields(s, t));
    } else if e.id.is_none() {
        body = body.children(super::code_hire_brain::acting_note(s, t, phone));
    }
    let editing = e.id.is_some();
    if !editing {
        let open = s.crew_ui.more_open;
        body = body.child(field(t, "Apps", phone, super::hire::apps(s, t, phone, locked))).child(
            row()
                .key("crew-hire-more")
                .role("button")
                .label("More options")
                .expanded(open)
                .focusable(true)
                .min_h(if phone { 44.0 } else { 32.0 })
                .items_center()
                .gap(6.0)
                .radius(6.0)
                .hover(t.colors.row_hover)
                .child(
                    icon(
                        if open {
                            &i::CHEVRON_DOWN
                        } else {
                            &i::CHEVRON_RIGHT
                        },
                        14.0,
                    )
                    .color(t.colors.muted_foreground),
                )
                .child(
                    text("More options")
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
                        .color(t.colors.secondary_foreground),
                )
                .child(note(t, "Title, model", phone))
                .on_press(|s: &mut State| s.crew_ui.more_open = !s.crew_ui.more_open),
        );
    }
    if editing || s.crew_ui.more_open {
        body = body
            .child(field(t, "Title", phone, title_input(s, t, "Title", phone)))
            .child(field(t, "Model", phone, model_input(s, t, phone)));
    }
    let body = body.children(problems(s, t, phone)).thin_bar(t);
    let foot = if phone { ButtonSize::Touch } else { ButtonSize::Sm };
    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(cancel_button(s, t, ButtonVariant::Secondary, foot))
        .child(save_button(s, t, foot));
    (body, footer)
}

/// One field-like control: "Agent · model", a Recommended tag, and the menu chevron.
pub(super) fn runs_on(s: &State, t: &'static Tokens, phone: bool, locked: bool) -> El {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    let agent = s.session.composer.agents.iter().find(|a| a.id == e.agent);
    let model = if e.model.text.trim().is_empty() {
        "Agent default"
    } else {
        e.model.text.trim()
    };
    let words = agent.map_or_else(
        || "Choose an agent".to_owned(),
        |a| format!("{} · {model}", a.name),
    );
    let recommended = agent.is_some()
        && super::members::recommended_agent(&s.session.composer.agents) == Some(e.agent.as_str());
    let size = if phone { 15.0 } else { 14.0 };
    row()
        .key("crew-runs-on")
        .role("button")
        .label(format!("Runs on {words}"))
        .expanded(s.overlays.is_open(RUNS_MENU))
        .focusable(!locked)
        .disabled(locked)
        .w_full()
        .h(if phone { 44.0 } else { 40.0 })
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(t.colors.card)
        .border(1.0, t.colors.border.alpha(0.6))
        .hover(t.colors.row_hover)
        .children(agent.map(|a| {
            let data = crate::agent_icons::agent_ref_data(s, &a.id, Some(a.name.as_str()));
            crate::agent_icons::glyph(s, t, &data, 16.0)
        }))
        .child(
            text(words)
                .font(sans(size, 400.0, 20.0))
                .color(t.colors.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(recommended.then(|| {
            text("Recommended")
                .font(sans(size, 400.0, 20.0))
                .color(t.colors.muted_foreground)
        }))
        .child(icon(&i::CHEVRONS_UP_DOWN, 14.0).color(t.colors.muted_foreground))
        .on_press(|s: &mut State| {
            if s.overlays.is_open(RUNS_MENU) {
                s.close(RUNS_MENU);
            } else if s.crew_ui.editor.as_ref().is_some_and(|e| !e.saving) {
                s.close(super::face_picker::FACE_POPOVER);
                s.overlays.open(RUNS_MENU);
            }
        })
}
