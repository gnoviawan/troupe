//! The goal an OpenCode chat works toward, above the composer: its objective, status and
//! rounds, with Pause or Resume and Clear.

use model::acp::opencode_goal::{Goal, GoalControl, GoalStatus};
use rune::{El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::strips::status_card;
use crate::base::write_gate;
use crate::type_::{TEXT_SM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use crate::{Button, ButtonSize, ButtonVariant};

/// Whether the controls take a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Open,
    /// The chat is not connected, or a control waits to be sent.
    Off,
    /// A server that admits no remote writes.
    Gated,
}

/// The goal of the chat `session_id`. `press` runs a control.
pub fn card<S: 'static>(t: &'static Tokens, session_id: &str, goal: &Goal, access: Access, phone: bool, press: fn(&mut S, String, GoalControl)) -> El {
    let c = &t.colors;
    let key = format!("goal-{session_id}");
    let (glyph, ink) = match goal.status {
        GoalStatus::Active => (&i::CIRCLE_DOT, c.primary),
        GoalStatus::Paused => (&i::PAUSE, c.warning),
        GoalStatus::Complete => (&i::CIRCLE_CHECK, c.success),
    };
    let (body, small, strong) = if phone { (TEXT_TOUCH, TEXT_TOUCH, TEXT_TOUCH_MEDIUM) } else { (TEXT_SM, TEXT_XS, TEXT_XS_MEDIUM) };
    let state = format!("{} \u{b7} {}", goal.status.label(), goal.rounds_label());
    let mut head = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(text("Goal").font(strong).color(c.foreground).single_line())
        .child(text(state.clone()).key(format!("{key}-status")).font(small).color(c.muted_foreground).single_line());
    let reason = goal.reason.as_deref().filter(|reason| !reason.trim().is_empty());
    if let Some(reason) = reason.filter(|_| !phone) {
        head = head.child(text(format!("\u{b7} {reason}")).key(format!("{key}-reason")).font(small).color(c.muted_foreground).single_line().truncate().min_w(0.0).shrink());
    }
    let objective = goal.objective.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(head)
        .child(text(objective).key(format!("{key}-objective")).font(body).color(c.foreground).wrap().max_lines(2).min_w(0.0).help(goal.objective.clone()))
        .children(reason.filter(|_| phone).map(|reason| text(reason.to_owned()).key(format!("{key}-reason")).font(small).color(c.muted_foreground).wrap().max_lines(2).min_w(0.0)));
    let buttons: Vec<El> = goal
        .controls()
        .iter()
        .map(|&control| {
            let id = session_id.to_owned();
            let button = Button::new(control.label()).size(if phone { ButtonSize::Touch } else { ButtonSize::Xs }).disabled(access != Access::Open);
            let button = if control == GoalControl::Clear { button.variant(ButtonVariant::Ghost).rest_ink(c.muted_foreground) } else { button.variant(ButtonVariant::Secondary) };
            let mut button = button.build(t).key(format!("{key}-{}", control.word())).label(format!("{} goal", control.label()));
            if access == Access::Open {
                button = button.on_press(move |s: &mut S| press(s, id.clone(), control));
            }
            write_gate(t, access == Access::Gated, button)
        })
        .collect();
    let mark = row().mt(if phone { 4.0 } else { 1.0 }).child(icon(glyph, 14.0).color(ink)).a11y_hidden();
    let frame = if phone {
        col()
            .w_full()
            .padding(12.0)
            .child(row().w_full().gap(10.0).items_start().child(mark).child(words))
            .child(row().w_full().gap(8.0).justify_end().flex_wrap().children(buttons))
    } else {
        row().w_full().px(12.0).py(8.0).child(row().grow(1.0).min_w(0.0).gap(10.0).items_start().child(mark).child(words)).child(row().gap(4.0).items_center().children(buttons))
    };
    let frame = status_card(t, frame).key(key).role("region").label(format!("Goal: {}. {state}", goal.objective));
    if phone { frame.items_start() } else { frame }
}
