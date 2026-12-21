//! `AutomationSuggestionCard`: a repeated ask and its three answers, shown above a chat's
//! composer ("This looks repeatable"). Create and Don't suggest write to the host, so a
//! read-only server gates them; Not now is local to this device and stays.

use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::base::{READ_ONLY_SERVER_REASON, write_gate};
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_SEMIBOLD, TEXT_XS, TEXT_XS_RELAXED, TEXT_XS_SEMIBOLD};
use crate::{Button, ButtonSize, ButtonVariant};

/// The card's handlers, each given the chat's session id.
pub struct Answers<S> {
    pub create: fn(&mut S, String),
    pub later: fn(&mut S, String),
    pub dismiss: fn(&mut S, String),
}

/// The card for the chat `session_id`: `copy` is `suggestionCopy`, `busy` an answer in flight,
/// `gated` a server that admits no remote writes.
pub fn card<S: 'static>(t: &'static Tokens, session_id: &str, copy: &str, busy: bool, gated: bool, phone: bool, answers: Answers<S>) -> El {
    let c = &t.colors;
    let size = if phone { ButtonSize::Touch } else { ButtonSize::Sm };
    // Phone text is 15px at least; desktop keeps React's text-xs.
    let (title, body, note) = if phone { (TEXT_TOUCH_SEMIBOLD, TEXT_TOUCH, TEXT_TOUCH) } else { (TEXT_XS_SEMIBOLD, TEXT_XS_RELAXED, TEXT_XS) };
    let button = |label: &str, variant: ButtonVariant, key: &str, disabled: bool, on: fn(&mut S, String)| {
        let id = session_id.to_owned();
        Button::new(label).variant(variant).size(size).disabled(disabled).build(t).key(format!("automation-suggestion-{key}-{session_id}")).on_press(move |s: &mut S| on(s, id.clone()))
    };
    let head = row()
        .w_full()
        .gap(10.0)
        .items_start()
        .child(row().mt(2.0).size(24.0, 24.0).center().radius(6.0).border(1.0, c.primary.alpha(0.3)).fill(c.primary.alpha(0.1)).child(icon(&i::CALENDAR_CLOCK, 13.0).color(c.primary)))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text("This looks repeatable").font(title).color(c.foreground))
                .child(text(copy.to_owned()).font(body).color(c.muted_foreground).wrap_anywhere().mt(2.0)),
        );
    let actions = row()
        .w_full()
        .mt(10.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(write_gate(t, gated, button("Create automation", ButtonVariant::Default, "create", gated || busy, answers.create)))
        .child(button("Not now", ButtonVariant::Outline, "later", busy, answers.later))
        .child(write_gate(t, gated, button("Don't suggest this again", ButtonVariant::Ghost, "dismiss", gated || busy, answers.dismiss)));
    let mut card = col()
        .key(format!("automation-suggestion-card-{session_id}"))
        .role("region")
        .label("This looks repeatable")
        .w_full()
        .px(if phone { 14.0 } else { 16.0 })
        .py(12.0)
        .radius(16.0)
        .border(1.0, c.border)
        .fill(c.card)
        .child(head)
        .child(actions);
    if gated {
        card = card.child(text(READ_ONLY_SERVER_REASON).font(note).color(c.muted_foreground).mt(8.0));
    }
    crate::paint::shadows(card, &t.shadows.elevation_xs)
}
