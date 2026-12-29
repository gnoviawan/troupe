//! How a hire in Code thinks and asks (mockup 54): the thinking level, what it may do unasked and
//! which teammates it may ask. About edits the same three after the hire.

use model::crew_asks::Asks;
use rune::{El, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::crew_face::Motion;
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::about::{cached_options, level_name, levels};
use super::code_hire::{choice, choices};
use super::editor::{field, locked, note};
use crate::State;

/// Overlay key of the "+ Teammate" menu.
pub(super) const ASK_MENU: &str = "crew-can-ask-menu";

impl State {
    fn hire_acting(&mut self, allow: bool) {
        if allow && self.crew_ui.approvals.view_only {
            return;
        }
        if let Some(e) = self.open_hire() {
            e.allow = allow;
        }
    }

    fn hire_thinking(&mut self, option: &str, value: &str) {
        if let Some(e) = self.open_hire() {
            e.thinking = Some((option.to_owned(), value.to_owned()));
        }
    }

    fn toggle_hire_can_ask(&mut self, id: &str) {
        let Some(e) = self.open_hire() else { return };
        if e.can_ask.iter().any(|x| x == id) {
            e.can_ask.retain(|x| x != id);
        } else {
            e.can_ask.push(id.to_owned());
        }
    }
}

/// Ask me first, or Without asking. A device that may not approve cannot pick the second.
pub(super) fn acting(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let e = s.crew_ui.editor.as_ref()?;
    let locked = locked(s);
    let pick = |key: &str, words: &str, allow: bool, locked: bool| {
        choice(t, key.to_owned(), words, e.allow == allow, locked, phone)
            .on_press(move |s: &mut State| s.hire_acting(allow))
    };
    Some(choices(
        t,
        "crew-hire-acting",
        "Before acting",
        vec![
            pick("crew-hire-ask-first", "Ask me first", false, locked),
            pick("crew-hire-just-do-it", "Without asking", true, locked || s.crew_ui.approvals.view_only),
        ],
    ))
}

/// What Without asking means, or that the picked AI does not ask about everything.
pub(super) fn acting_note(s: &State, t: &Tokens, phone: bool) -> Option<El> {
    let e = s.crew_ui.editor.as_ref()?;
    let agent = s.hire_agent_name(e);
    let words = match e.asks(s.crew.asks.as_ref()) {
        _ if e.allow => "Troupe says yes to what they ask, except when they want to change how much they may do.".to_owned(),
        // Only Code's form can pick Without asking.
        Asks::Cannot if e.in_code => {
            format!("{agent} can't ask you first, so a message would never reach them. Pick another one, or Without asking.")
        }
        Asks::Cannot => format!("{agent} can't ask you first, so a message would never reach them. Pick another AI."),
        Asks::OnlyAnswers => format!("{agent} only answers while it has to ask first. It changes nothing."),
        Asks::Refuses | Asks::First | Asks::Unsaid => return None,
        // Only a mode that asks is copied, so this is how the agent itself starts.
        Asks::SomeThings | Asks::Never => format!("{agent} starts out doing some things without asking you."),
    };
    Some(note(t, words, phone).key("crew-hire-acting-note"))
}

/// The thinking levels, once an earlier chat has shown which ones the picked agent has.
pub(super) fn thinking(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let e = s.crew_ui.editor.as_ref()?;
    let levels = levels(&cached_options(s, &e.agent))?;
    let copied = || {
        let profile = e.profile.as_ref().filter(|p| p.agent_id == e.agent)?;
        profile.options.get(&levels.option).cloned()
    };
    let picked = e
        .thinking
        .as_ref()
        .filter(|(option, _)| *option == levels.option)
        .map(|(_, value)| value.clone())
        .or_else(copied)
        .or_else(|| levels.stored.clone());
    let locked = locked(s);
    let items = levels
        .values
        .iter()
        .map(|v| {
            let (option, value) = (levels.option.clone(), v.value.clone());
            let on = picked.as_deref() == Some(v.value.as_str());
            choice(t, format!("crew-hire-thinking-{}", v.value), &level_name(v), on, locked, phone)
                .on_press(move |s: &mut State| s.hire_thinking(&option, &value))
        })
        .collect();
    Some(choices(t, "crew-hire-thinking", "Thinking", items))
}

/// The teammates picked so far and the button that adds one. None on an empty crew.
pub(super) fn can_ask(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let e = s.crew_ui.editor.as_ref()?;
    if s.crew.members.is_empty() {
        return None;
    }
    let c = &t.colors;
    let chips = s.crew.members.iter().filter(|m| e.can_ask.contains(&m.id)).map(|m| {
        row()
            .key(format!("crew-hire-can-ask-{}", m.id))
            .h(if phone { 28.0 } else { 24.0 })
            .px(8.0)
            .gap(6.0)
            .items_center()
            .radius(6.0)
            .fill(c.muted)
            .child(super::member_view::avatar(s, m, 14.0, Motion::Still))
            .child(
                text(m.name.clone())
                    .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                    .color(c.secondary_foreground)
                    .single_line(),
            )
    });
    let add = Button::new("Teammate")
        .icon(&i::PLUS)
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(locked(s))
        .build(t)
        .label("Pick the teammates they can ask")
        .key("crew-hire-can-ask")
        .expanded(s.overlays.is_open(ASK_MENU))
        .on_press(|s: &mut State| {
            if s.overlays.is_open(ASK_MENU) {
                s.close(ASK_MENU);
            } else {
                s.overlays.open(ASK_MENU);
            }
        });
    Some(row().gap(8.0).flex_wrap().items_center().children(chips).child(add))
}

pub(super) fn ask_menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(e) = s.crew_ui.editor.as_ref().filter(|_| s.overlays.is_open(ASK_MENU)) else {
        return;
    };
    let mut menu = Menu::new(ASK_MENU)
        .name("Can ask")
        .width(if phone { 280.0 } else { 232.0 })
        .touch(phone)
        .open(true)
        .on_close(|s: &mut State| s.close(ASK_MENU));
    for m in &s.crew.members {
        let id = m.id.clone();
        menu = menu.item(MenuItem::new(m.name.clone()).checked(e.can_ask.contains(&m.id)).on_select(
            move |s: &mut State| {
                s.toggle_hire_can_ask(&id);
                s.close(ASK_MENU);
            },
        ));
    }
    menu.overlay(t, layer, "crew-hire-can-ask");
}

/// The same three as fields of the phone's form, and where the hire works.
pub(super) fn fields(s: &State, t: &'static Tokens) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(control) = thinking(s, t, true) {
        out.push(field(t, "Thinking", true, row().w_full().child(control)));
    }
    if let Some(control) = acting(s, t, true) {
        out.push(field(t, "Before acting", true, row().w_full().child(control)).children(acting_note(s, t, true)));
    }
    if let Some(control) = can_ask(s, t, true) {
        out.push(field(t, "Can ask", true, control));
    }
    out.extend(super::hire_works::phone_field(s, t));
    out
}
