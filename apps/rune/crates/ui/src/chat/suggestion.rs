//! `AutomationSuggestionCard`: a repeated ask and its three answers, shown above a chat's
//! composer ("This looks repeatable"). Create and Don't suggest write to the host, so a
//! read-only server gates them; Not now is local to this device and stays.

use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::prompt_card::{INSET, Weight, actions, answer, panel};
use crate::base::{READ_ONLY_SERVER_REASON, write_gate};
use crate::type_::{TEXT_SM, TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS};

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
    let button = |label: &str, weight: Weight, key: &str, disabled: bool, on: fn(&mut S, String)| {
        let id = session_id.to_owned();
        answer(t, label, weight, phone).disabled(disabled).build(t).key(format!("automation-suggestion-{key}-{session_id}")).on_press(move |s: &mut S| on(s, id.clone()))
    };
    let (title, body, note) = if phone { (TEXT_TOUCH_MEDIUM, TEXT_TOUCH, TEXT_TOUCH) } else { (TEXT_SM_MEDIUM, TEXT_SM, TEXT_XS) };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text("This looks repeatable").font(title).color(c.foreground))
        .child(text(copy.to_owned()).font(body).color(c.muted_foreground).wrap_anywhere());
    let tile = row().mt(2.0).size(24.0, 24.0).center().radius(6.0).fill(c.muted).child(icon(&i::CALENDAR_CLOCK, 14.0).color(c.primary)).a11y_hidden();
    let gated_button = |b: El| write_gate(t, gated, b);
    let answers = vec![
        gated_button(button("Create automation", Weight::Primary, "create", gated || busy, answers.create)),
        button("Not now", Weight::Secondary, "later", busy, answers.later),
        gated_button(button("Don\u{2019}t suggest this again", Weight::Quiet, "dismiss", gated || busy, answers.dismiss)),
    ];
    let mut card = col()
        .key(format!("automation-suggestion-card-{session_id}"))
        .role("region")
        .label("This looks repeatable")
        .w_full()
        .gap(12.0)
        .px(INSET)
        .py(12.0)
        .child(row().w_full().gap(10.0).items_start().child(tile).child(words))
        .child(actions(phone, answers, Vec::new()));
    if gated {
        card = card.child(text(READ_ONLY_SERVER_REASON).font(note).color(c.muted_foreground).wrap());
    }
    panel(t, card)
}
