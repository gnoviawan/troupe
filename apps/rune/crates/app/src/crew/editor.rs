//! Hiring and job editing, using the same installed agent list as new chat.
use crate::State;
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::{Dialog, FieldMenu, Menu, MenuItem, Sheet, SheetSide};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input, Textarea};

/// Overlay key of the "Runs on" agent menu.
pub const RUNS_MENU: &str = "crew-runs-on-menu";

/// Close the member editor and every popover its form can open.
pub(crate) fn close_editor(s: &mut State) {
    s.crew_ui.editor = None;
    s.close(RUNS_MENU);
    s.close(super::face_picker::FACE_POPOVER);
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
    if s.overlays.is_open(RUNS_MENU) {
        runs_menu(s, t, layer);
    }
    if s.crew_ui.editor.is_some() && s.overlays.is_open(super::face_picker::FACE_POPOVER) {
        super::face_picker::overlay(s, t, phone, layer);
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

pub(super) fn form(s: &State, t: &'static Tokens, phone: bool) -> (El, El) {
    let e = s.crew_ui.editor.as_ref().expect("open editor");
    let locked = e.saving || s.crew.read_only;
    let role_locked = e.role_locked;
    let size = if phone { 15.0 } else { 14.0 };
    let field = |title: &str, control: El| {
        col()
            .w_full()
            .gap(6.0)
            .child(
                text(title.to_owned())
                    .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, 18.0))
                    .color(t.colors.secondary_foreground),
            )
            .child(control)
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
        .gap(16.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .child(super::face_picker::header(s, field("Name", name_input)));
    let role_input = Textarea::new(&e.role)
        .label("Role")
        .rows(3)
        .coarse(phone)
        .disabled(locked || role_locked)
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
        });
    let mut role = field(&format!("What {shown} will do"), role_input);
    if role_locked {
        role = role.child(
            text(super::members::ROLE_TOO_LONG)
                .font(sans(size, 400.0, 20.0))
                .color(t.colors.muted_foreground)
                .wrap()
                .key("crew-hire-role-locked"),
        );
    }
    // The cap is far past any role a person writes, so the count shows only close to it.
    if e.role.text.len() * 10 >= model::crew::MAX_ROLE_BYTES * 9 {
        role = role.child(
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
    let agents = &s.session.composer.agents;
    let hint = match agents.iter().find(|a| a.id == e.agent) {
        Some(a) => note(format!(
            "Uses {}'s sign-in on this computer. Any installed agent works too.",
            a.name
        )),
        None if agents.is_empty() => row().w_full().child(
            Button::new("Install an agent to get started")
                .variant(ButtonVariant::Secondary)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
                .build(t)
                .key("crew-hire-install-agent")
                .on_press(|s: &mut State| s.open_settings(Some(model::settings::agents::PAGE))),
        ),
        None => note("Pick the agent this teammate runs on.".to_owned()),
    };
    body = body.child(role).child(field("Runs on", runs_on(s, t, phone, locked)).child(hint));
    let editing = e.id.is_some();
    if !editing {
        let open = s.crew_ui.more_open;
        body = body.child(field("Apps", super::hire::apps(s, t, phone, locked))).child(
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
                .child(note("Title, model".to_owned()))
                .on_press(|s: &mut State| s.crew_ui.more_open = !s.crew_ui.more_open),
        );
    }
    if editing || s.crew_ui.more_open {
        let title = Input::new(&e.title)
            .label("Title")
            .coarse(phone)
            .disabled(locked)
            .build(t)
            .key("crew-hire-title")
            .on_edit_menu(|s: &mut State| {
                &mut s.crew_ui.editor.as_mut().expect("open editor").title
            });
        let model = Input::new(&e.model)
            .label("Model")
            .placeholder("Agent default")
            .coarse(phone)
            .disabled(locked)
            .build(t)
            .key("crew-hire-model")
            .on_edit_menu(|s: &mut State| {
                &mut s.crew_ui.editor.as_mut().expect("open editor").model
            });
        body = body.child(field("Title", title)).child(field("Model", model));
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
    let foot = if phone { ButtonSize::Touch } else { ButtonSize::Sm };
    let footer = row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Secondary)
                .size(foot)
                .disabled(e.saving)
                .build(t)
                .on_press(close_editor),
        )
        .child(
            Button::new(save)
                .size(foot)
                .disabled(locked)
                .build(t)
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
