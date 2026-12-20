//! Hiring and job editing, using the same installed agent list as new chat.
use crate::State;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Dialog, FieldMenu, Menu, MenuItem, Sheet, SheetSide};
use ui::type_::sans;
use ui::{Button, ButtonVariant, Input, Textarea};

/// Overlay key of the "Runs on" agent menu.
pub const RUNS_MENU: &str = "crew-runs-on-menu";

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
                    s.crew_ui.editor = None;
                }
            })
            .build(t, layer);
    }
    if s.overlays.is_open(RUNS_MENU) {
        runs_menu(s, t, layer);
    }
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
                    e.agent = id.clone();
                    e.model = rune::TextEdit::new("");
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

pub(super) fn form(s: &State, t: &'static Tokens, phone: bool) -> (El, El) {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    let locked = e.saving || s.crew.read_only;
    let role_locked = e.role_locked
        || e.id
            .as_ref()
            .is_some_and(|id| s.crew.truncated_roles.contains(id));
    let size = if phone { 15.0 } else { 14.0 };
    let label = |title: &str| {
        text(title.to_owned())
            .font(sans(size, 500.0, 20.0))
            .color(t.colors.foreground)
    };
    let note = |words: String| {
        text(words)
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 18.0))
            .color(t.colors.muted_foreground)
            .wrap()
    };
    let name = e.name.text.trim();
    let shown = if name.is_empty() {
        "your teammate"
    } else {
        name
    };
    let avatar = super::portraits::face(
        s,
        t,
        &e.avatar,
        if name.is_empty() { "?" } else { name },
        72.0,
    )
    .key("crew-hire-avatar")
    .role("button")
    .label("Choose a portrait")
    .focusable(!locked)
    .on_press(|s: &mut State| {
        if s.crew_ui.editor.as_ref().is_some_and(|e| !e.saving) {
            s.crew_ui.portraits_open = !s.crew_ui.portraits_open;
        }
    });
    let name_input = Input::new(&e.name)
        .label("Name")
        .coarse(phone)
        .disabled(locked)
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
        });
    let mut body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .child(
            row().w_full().gap(14.0).items_center().child(avatar).child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .child(label("Name"))
                    .child(name_input),
            ),
        );
    if s.crew_ui.portraits_open {
        body = body.child(portrait_grid(s, t, phone, locked));
    }
    body = body.child(label(&format!("What {shown} will do")).pt(8.0));
    if role_locked {
        body = body.child(
            text(super::members::ROLE_TOO_LONG)
                .font(sans(size, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .wrap()
                .key("crew-hire-role-locked"),
        );
    }
    body = body
        .child(
            Textarea::new(&e.role)
                .label("Role")
                .rows(4)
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
        )
        .child(label("Runs on").pt(8.0))
        .child(runs_on(s, t, phone, locked));
    let agent = s.session.composer.agents.iter().find(|a| a.id == e.agent);
    body = body.child(note(match agent {
        Some(a) => format!(
            "Uses {}'s sign-in on this computer. Any installed agent works too.",
            a.name
        ),
        None => "Install an agent in Settings, then pick it here.".to_owned(),
    }));
    let editing = e.id.is_some();
    if !editing {
        let open = s.crew_ui.more_open;
        body = body.child(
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
                        .font(sans(size, 400.0, 20.0))
                        .color(t.colors.muted_foreground),
                )
                .child(note("Title, model".to_owned()))
                .on_press(|s: &mut State| s.crew_ui.more_open = !s.crew_ui.more_open),
        );
    }
    if editing || s.crew_ui.more_open {
        body = body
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
                    }),
            )
            .child(label("Model"))
            .child(
                Input::new(&e.model)
                    .label("Model")
                    .placeholder("Agent default")
                    .coarse(phone)
                    .disabled(locked)
                    .build(t)
                    .key("crew-hire-model")
                    .on_edit_menu(|s: &mut State| {
                        &mut s.crew_ui.editor.as_mut().expect("open editor").model
                    }),
            );
    }
    if let Some(error) = &e.error {
        body = body.child(
            text(error.clone())
                .font(sans(size, 400.0, 20.0))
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
    let save = if e.saving {
        "Saving…".to_owned()
    } else if editing {
        "Save changes".to_owned()
    } else if name.is_empty() {
        "Hire teammate".to_owned()
    } else {
        format!("Hire {name}")
    };
    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .disabled(e.saving)
                .build(t)
                .min_h(44.0)
                .on_press(|s: &mut State| {
                    s.crew_ui.editor = None;
                    s.close(RUNS_MENU);
                }),
        )
        .child(
            Button::new(save)
                .disabled(locked)
                .build(t)
                .min_h(44.0)
                .key("crew-hire-save")
                .on_press(|s: &mut State| s.save_crew_member(false)),
        );
    (body, footer)
}

/// One field-like control: "Agent · model", a Recommended tag, and the menu chevron.
fn runs_on(s: &State, t: &'static Tokens, phone: bool, locked: bool) -> El {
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
        .h(44.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .border(1.0, t.colors.border)
        .hover(t.colors.row_hover)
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
        .child(icon(&i::CHEVRON_DOWN, 14.0).color(t.colors.muted_foreground))
        .on_press(|s: &mut State| {
            if s.overlays.is_open(RUNS_MENU) {
                s.close(RUNS_MENU);
            } else if s.crew_ui.editor.as_ref().is_some_and(|e| !e.saving) {
                s.overlays.open(RUNS_MENU);
            }
        })
}

fn portrait_grid(s: &State, t: &'static Tokens, phone: bool, locked: bool) -> El {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    let mut grid = row()
        .key("crew-hire-portraits")
        .w_full()
        .gap(8.0)
        .py(4.0)
        .flex_wrap();
    for key in model::crew::AVATARS {
        grid = grid.child(
            super::portraits::face(s, t, key, key, if phone { 44.0 } else { 40.0 })
                .key(format!("crew-avatar-{key}"))
                .border(if e.avatar == key { 2.0 } else { 0.0 }, t.colors.primary)
                .role("button")
                .label(format!("Choose {key} portrait"))
                .focusable(!locked)
                .on_press(move |s: &mut State| {
                    if let Some(e) = &mut s.crew_ui.editor
                        && !e.saving
                    {
                        e.avatar = key.into();
                        s.crew_ui.portraits_open = false;
                    }
                }),
        );
    }
    grid
}
