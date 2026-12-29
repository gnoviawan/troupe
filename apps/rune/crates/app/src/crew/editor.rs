//! The form that hires a teammate, and the sheets that change one later: their name and face, and
//! what they think with. It draws fields; where they scroll is the page's or the sheet's to say.
use crate::State;
use model::automations::agents::{Picker, model_picker};
use rune::{El, ScrollSpec, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::overlay::mobile_sheet::safe_area_bottom;
use ui::ThinBar as _;
use ui::overlay::{FieldMenu, Menu, MenuItem, MobileSheet, Sheet};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Input, Textarea};

use super::hire_form::{Editor, MAX_NAME, NO_NAME};
use super::rule_sheet::{self, WIDTH};
use super::{hire_kept, keep_draft};

/// Overlay key of the menu that picks the AI.
pub const RUNS_MENU: &str = "crew-runs-on-menu";
/// Overlay key of the menu that picks its model.
const MODEL_MENU: &str = "crew-hire-model-menu";

/// Close the member editor and every popover its form can open.
pub(crate) fn close_editor(s: &mut State) {
    let closed = s.crew_ui.editor.take();
    if closed.is_some_and(|e| e.id.is_none() && e.in_code) {
        s.drop_hire_tab();
    }
    if s.crew_ui.throw_away.is_some_and(|form| form.key == hire_kept::FORM.key) {
        keep_draft::closed(s);
    }
    s.take_hire_back();
    s.close(RUNS_MENU);
    s.close(MODEL_MENU);
    s.close(super::face_picker::FACE_POPOVER);
    s.close(super::code_hire_brain::ASK_MENU);
    s.close(super::hire_works::PROJECT_MENU);
    s.close(super::code_hire_page::START_MENU);
}

/// `phone` is the window on a phone.
pub fn layer(s: &State, t: &'static Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let touch = phone.is_some();
    if let Some(e) = &s.crew_ui.editor
        && let Some(id) = &e.id
    {
        let member = s.crew.members.iter().find(|m| m.id == *id);
        let title = if e.brain {
            format!("What {} thinks with", member.map_or("your teammate", |m| m.name.as_str()))
        } else {
            "Edit name and face".to_owned()
        };
        let fields = if e.brain { brain_fields(s, t, touch) } else { who_fields(s, t, touch) };
        let body = fields.into_iter().chain(problems(s, t, touch));
        let close = |s: &mut State| {
            if !s.crew_ui.editor.as_ref().is_some_and(|e| e.saving) {
                close_editor(s);
            }
        };
        match phone {
            Some(window) => {
                let form = col()
                    .key("crew-edit-form")
                    .w_full()
                    .shrink()
                    .min_h(0.0)
                    .gap(16.0)
                    .px(28.0)
                    .pt(4.0)
                    .pb(16.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .children(body)
                    .thin_bar(t);
                // Under the form, not in it, as every sheet of Crew has it: the way out is its ✕.
                let foot = row()
                    .key("crew-edit-foot")
                    .w_full()
                    .px(28.0)
                    .pt(12.0)
                    .child(save_button(s, t, ButtonSize::Touch).grow(1.0));
                let rule = el().h(0.5).w_full().fill(t.colors.border).a11y_hidden();
                MobileSheet::new("crew-hire", title)
                    .open(true)
                    .fill()
                    .close_button()
                    .child(col().w_full().shrink().min_h(0.0).child(form).child(rule).child(foot))
                    .on_close(close)
                    .build(t, window, layer);
            }
            None => {
                let shell = &s.layout.record;
                let rail = if shell.rail_expanded { shell.rail_width as f32 } else { ui::shell::COLLAPSED_RAIL };
                let foot = row()
                    .key("crew-edit-foot")
                    .w_full()
                    .gap(8.0)
                    .justify_end()
                    .child(cancel_button(s, t, ButtonVariant::Secondary, ButtonSize::Xs))
                    .child(save_button(s, t, ButtonSize::Xs));
                Sheet::new("crew-hire", title)
                    .pane(WIDTH)
                    .page(rail, ui::shell::TOP_ROW)
                    .child(rule_sheet::part(t, "crew-edit-form").gap(16.0).children(body))
                    .footer(foot)
                    .open(true)
                    .on_close(close)
                    .build(t, layer);
            }
        }
    }
    form_menus(s, t, touch, layer);
    super::pause::dialog(s, t, touch, layer);
    super::about::let_go_dialog(s, t, touch, layer);
    // "Sign in" of the form and of Brain, over the sheet it may be pressed in.
    crate::settings_accounts_dialogs::dialogs(s, t, layer);
}

/// What the open form hangs over itself: its menus, the face picker and a hire's "Throw this away?".
pub(super) fn form_menus(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(e) = &s.crew_ui.editor else { return };
    if s.overlays.is_open(RUNS_MENU) {
        runs_menu(s, t, e, phone, layer);
    }
    if s.overlays.is_open(MODEL_MENU) {
        model_menu(s, t, e, phone, layer);
    }
    if s.overlays.is_open(super::code_hire_page::START_MENU) {
        super::code_hire_page::start_menu(s, t, e, layer);
    }
    if s.overlays.is_open(super::face_picker::FACE_POPOVER) {
        super::face_picker::overlay(s, t, phone, layer);
    }
    if e.id.is_none() {
        keep_draft::question(s, t, &hire_kept::FORM, phone, layer);
    }
}

const BRAIN: &str = "Thinks with";

fn runs_menu(s: &State, t: &'static Tokens, e: &Editor, phone: bool, layer: &mut Vec<El>) {
    let recommended = super::hire_ai::recommended_agent(&s.session.composer.agents);
    let mut menu = Menu::new(RUNS_MENU)
        .name(BRAIN)
        .width(320.0)
        .touch(phone)
        .open(true)
        .on_close(|s: &mut State| s.close(RUNS_MENU));
    if s.session.composer.agents.is_empty() {
        menu = menu.item(MenuItem::new("Nothing is set up yet").disabled(true));
    }
    for agent in &s.session.composer.agents {
        let id = agent.id.clone();
        let mut item = MenuItem::new(agent_label(e, &agent.id, &agent.name)).picked(agent.id == e.agent).on_select(
            move |s: &mut State| {
                if let Some(e) = &mut s.crew_ui.editor
                    && !e.saving
                {
                    e.pick_agent(&id);
                    e.agent_picked = true;
                }
                s.close(RUNS_MENU);
            },
        );
        if recommended == Some(agent.id.as_str()) {
            item = item.badge("Recommended");
        }
        menu = menu.item(item);
    }
    menu.overlay(t, layer, "crew-runs-on");
}

/// The models of the picked agent, when it has more than one or one was picked.
fn models(s: &State, e: &Editor) -> Option<Picker> {
    let models = s.agent_models(&e.agent);
    let picked = (!e.model.is_empty()).then_some(e.model.as_str());
    (models.len() > 1 || picked.is_some()).then(|| {
        let mut picker = model_picker(&e.agent, &models, picked);
        // The first is the AI's own choice, by the name About has for it.
        picker.options[0].label = super::about::USUAL.to_owned();
        picker
    })
}

fn model_menu(s: &State, t: &'static Tokens, e: &Editor, phone: bool, layer: &mut Vec<El>) {
    let Some(picker) = models(s, e) else { return };
    let mut menu = Menu::new(MODEL_MENU)
        .name("Model")
        .width(264.0)
        .touch(phone)
        .open(true)
        .on_close(|s: &mut State| s.close(MODEL_MENU));
    for (n, option) in picker.options.into_iter().enumerate() {
        let value = option.value;
        menu = menu.item(MenuItem::new(option.label).picked(picker.selected == Some(n)).on_select(move |s: &mut State| {
            if let Some(e) = s.crew_ui.editor.as_mut().filter(|e| !e.saving) {
                e.model.clone_from(&value);
            }
            s.close(MODEL_MENU);
        }));
    }
    menu.overlay(t, layer, "crew-hire-model");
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

fn open_editor(s: &State) -> &Editor {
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
        .max_len(MAX_NAME)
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

pub(super) fn title_input(s: &State, t: &'static Tokens, phone: bool) -> El {
    Input::new(&open_editor(s).title)
        .label("Job")
        .coarse(phone)
        .disabled(locked(s))
        .build(t)
        .key("crew-hire-title")
        .max_len(MAX_NAME)
        .on_edit_menu(|s: &mut State| &mut s.crew_ui.editor.as_mut().expect("open editor").title)
}

/// The model's picker, when there is a choice to make.
pub(super) fn model_control(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let picker = models(s, open_editor(s))?;
    let words = picker.selected.and_then(|n| picker.options.get(n)).map_or("", |option| option.label.as_str());
    let control = picker_button(s, t, "crew-hire-model", MODEL_MENU, phone)
        .label(format!("Model {words}"))
        .child(picker_words(t, words, phone))
        .child(chevrons(t));
    Some(control)
}

/// Preview | Markdown, over [`role_body`].
pub(super) fn role_switch(s: &State, t: &'static Tokens) -> El {
    ui::Segmented::new("Role view", &["Preview", "Markdown"], usize::from(!open_editor(s).preview)).page(&[]).build(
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
        .label("What they will do")
        .placeholder("What should they do? For example: answer customers on WhatsApp and ask me before sending")
        .rows(if phone { 5 } else { 4 })
        .coarse(phone)
        .disabled(locked(s))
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

/// What is known about the sign-in of the picked AI, or how to get an AI. None while nothing is.
pub(super) fn runs_on_hint(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let e = open_editor(s);
    let agents = &s.session.composer.agents;
    if agents.iter().any(|a| a.id == e.agent) {
        let member = e.id.as_ref().and_then(|id| s.crew.members.iter().find(|m| m.id == *id));
        let chat = member.and_then(|m| super::about::member_chat_id(s, m));
        let known = s.sign_in_known(&e.agent, &s.hire_agent_name(e), chat.as_deref())?;
        let words = note(t, format!("{}.", known.words), phone);
        let Some(account) = known.missing else { return Some(words) };
        let sign_in = Button::new("Sign in")
            .variant(ButtonVariant::Secondary)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(t)
            .key("crew-hire-sign-in")
            .shrink_by(0.0)
            .on_press(move |s: &mut State| s.accounts_sign_in(account.clone()));
        return Some(
            row()
                .key("crew-hire-signed-out")
                .w_full()
                .gap(8.0)
                .items_center()
                .justify_between()
                .child(words.min_w(0.0).shrink())
                .child(sign_in),
        );
    }
    if !agents.is_empty() {
        return Some(note(t, "Pick the AI they think with.", phone));
    }
    Some(
        row().w_full().child(
            Button::new("Set up an AI")
                .variant(ButtonVariant::Secondary)
                .size(if phone { ButtonSize::Touch } else { ButtonSize::Sm })
                .build(t)
                .key("crew-hire-install-agent")
                .on_press(|s: &mut State| s.open_settings(Some(model::settings::agents::PAGE))),
        ),
    )
}

/// Why the last save did not go through.
pub(super) fn problems(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let error = open_editor(s).error.as_ref()?;
    Some(
        text(error.clone())
            .key("crew-hire-error")
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
            .color(t.colors.destructive)
            .wrap()
            .role("alert"),
    )
}

pub(super) fn cancel_button(s: &State, t: &'static Tokens, variant: ButtonVariant, size: ButtonSize) -> El {
    Button::new("Cancel")
        .variant(variant)
        .size(size)
        .disabled(open_editor(s).saving)
        .build(t)
        .key("crew-hire-cancel")
        .on_press(|s: &mut State| {
            if s.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none()) { s.leave_hire() } else { close_editor(s) }
        })
}

pub(super) fn save_button(s: &State, t: &'static Tokens, size: ButtonSize) -> El {
    let e = open_editor(s);
    let name = e.name.text.trim();
    let words = if e.saving {
        "Saving…".to_owned()
    } else if e.id.is_some() {
        "Save".to_owned()
    } else if name.is_empty() {
        "Hire".to_owned()
    } else {
        format!("Hire {name}")
    };
    let button = Button::new(words)
        .size(size)
        .disabled(locked(s) || !s.crew.loaded || name.is_empty())
        .build(t)
        .key("crew-hire-save")
        .on_press(|s: &mut State| s.save_crew_member(false));
    if name.is_empty() { button.help(NO_NAME) } else { button }
}

/// Their face, name and job.
fn who_fields(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    vec![
        super::face_picker::header(s, field(t, "Name", phone, name_input(s, t, phone))),
        field(t, "Job", phone, title_input(s, t, phone)),
    ]
}

/// The AI and, when it has more than one, its model.
fn brain_fields(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let mut out = vec![field(t, BRAIN, phone, runs_on(s, t, phone)).children(runs_on_hint(s, t, phone))];
    out.extend(model_control(s, t, phone).map(|control| field(t, "Model", phone, control)));
    out
}

/// The fields of a hire, as tall as they are: the page scrolls them.
pub(super) fn form(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = open_editor(s);
    let name = e.name.text.trim();
    let shown = if name.is_empty() { "they" } else { name };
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
                .children(e.in_code.then(|| role_switch(s, t))),
        )
        .child(role_body(s, t, phone));
    col()
        .w_full()
        .gap(if phone { 20.0 } else { 16.0 })
        .children(hire_kept::note(t, e, phone))
        .children(who_fields(s, t, phone))
        .children(super::code_hire::copied(s, t, phone))
        .child(role)
        .children(brain_fields(s, t, phone))
        .children(if e.in_code {
            super::code_hire_brain::fields(s, t)
        } else {
            super::code_hire_brain::acting_note(s, t, phone).into_iter().collect()
        })
        .child(field(t, "Apps", phone, super::hire::apps(s, t, phone, locked(s))))
}

/// Cancel and Hire under the form, where they stay on screen however long the form is.
pub(super) fn foot(s: &State, t: &'static Tokens, phone: bool) -> El {
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Sm };
    let save = save_button(s, t, size);
    let edge = if phone { 16.0 } else { 24.0 };
    col()
        .key("crew-hire-foot")
        .w_full()
        .px(edge)
        .pt(12.0)
        .pb(12.0 + if phone { safe_area_bottom() } else { 0.0 })
        .gap(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.colors.border)
        .children(problems(s, t, phone))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(cancel_button(s, t, ButtonVariant::Secondary, size))
                .child(if phone { save.grow(1.0) } else { save }),
        )
}

/// What the form calls an agent it lists: Crew by the AI's name, Code by the agent's own.
fn agent_label(e: &Editor, id: &str, name: &str) -> String {
    if e.in_code { name.to_owned() } else { model::setup::agents::crew_name(id, name) }
}

/// The AI, a Recommended tag, and the menu chevron.
pub(super) fn runs_on(s: &State, t: &'static Tokens, phone: bool) -> El {
    let e = open_editor(s);
    let agent = s.session.composer.agents.iter().find(|a| a.id == e.agent);
    let words = agent.map_or_else(|| "Pick one".to_owned(), |a| agent_label(e, &a.id, &a.name));
    let recommended = agent.is_some()
        && super::hire_ai::recommended_agent(&s.session.composer.agents) == Some(e.agent.as_str());
    picker_button(s, t, "crew-runs-on", RUNS_MENU, phone)
        .label(format!("{BRAIN} {words}"))
        .children(agent.map(|a| {
            let data = crate::agent_icons::agent_ref_data(s, &a.id, Some(a.name.as_str()));
            crate::agent_icons::glyph(s, t, &data, 16.0)
        }))
        .child(picker_words(t, &words, phone))
        .children(recommended.then(|| {
            text("Recommended")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 20.0))
                .color(t.colors.muted_foreground)
        }))
        .child(chevrons(t))
}

/// A field that opens `menu`, before its words.
pub(super) fn picker_button(s: &State, t: &'static Tokens, key: &'static str, menu: &'static str, phone: bool) -> El {
    let locked = locked(s);
    row()
        .key(key)
        .role("button")
        .expanded(s.overlays.is_open(menu))
        .focusable(!locked)
        .disabled(locked)
        .focus_ring(2.0, -2.0, t.colors.focus_ring)
        .w_full()
        .h(if phone { 44.0 } else { 36.0 })
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(t.colors.card)
        .border(1.0, if locked { t.colors.border } else { t.colors.field_border })
        .hover(t.colors.row_hover)
        .on_press(move |s: &mut State| {
            let open = s.overlays.is_open(menu);
            for other in [RUNS_MENU, MODEL_MENU, super::code_hire_page::START_MENU, super::face_picker::FACE_POPOVER] {
                s.close(other);
            }
            if !open && s.crew_ui.editor.as_ref().is_some_and(|e| !e.saving) {
                s.overlays.open(menu);
            }
        })
}

pub(super) fn picker_words(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
        .color(t.colors.foreground)
        .single_line()
        .truncate()
        .grow(1.0)
        .min_w(0.0)
}

pub(super) fn chevrons(t: &Tokens) -> El {
    icon(&i::CHEVRONS_UP_DOWN, 14.0).color(t.colors.muted_foreground)
}
