//! The rail's live marks (`indicators.tsx`, `project-chat-row.tsx`, `rail-agent-stack.tsx`):
//! a project row's activity spinner, needs-you pill and crash dot; a chat row's trail (spinner,
//! status dot or age) on the desktop rail and its status on the phone drawer; and a
//! multi-agent chat's icon stack. Builders only: the app adds presses.

use model::chat_activity::{LiveState, STACK_MAX, needs_you_label, stack_layout};
use rune::{Color, El, el, row, text};
use theme::Tokens;

use crate::Spinner;
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_SEMIBOLD, XS};

/// A `px` dot in a 12 px slot, on the lane of the 12 px spinner. Decorative.
fn dot_slot(fill: Color, px: f32) -> El {
    row()
        .size(12.0, 12.0)
        .shrink()
        .center()
        .a11y_hidden()
        .child(el().size(px, px).radius(px / 2.0).fill(fill))
}

/// `RunningMark`: the 12 px primary spinner of live work; `label` is its accessible name and
/// `help` its tooltip.
pub fn running_mark(t: &Tokens, label: &str, help: &str) -> El {
    row()
        .shrink()
        .items_center()
        .help(help.to_owned())
        .child(Spinner::new().size(12.0).label(label).build(t.colors.primary, false))
}

/// `CrashedMark`: a 6 px destructive dot in a 12 px slot, "Terminal crashed".
pub fn crash_mark(t: &Tokens) -> El {
    row()
        .size(12.0, 12.0)
        .shrink()
        .center()
        .role("img")
        .label("Terminal crashed")
        .help("Terminal crashed")
        .child(el().size(6.0, 6.0).radius(3.0).fill(t.colors.destructive).a11y_hidden())
}

/// `NeedsYouButton`: a 20 px warning pill with a 6 px dot and the count; the full words
/// ("3 need you") are its accessible name and tooltip. None for no request.
pub fn needs_you_pill(t: &Tokens, count: usize) -> Option<El> {
    if count == 0 {
        return None;
    }
    let c = &t.colors;
    let words = needs_you_label(count);
    Some(
        row()
            .role("button")
            .label(words.clone())
            .help(words)
            .h(20.0)
            .shrink()
            .px(6.0)
            .gap(4.0)
            .items_center()
            .radius(10.0)
            .fill(c.warning.alpha(0.1))
            .hover(c.warning.alpha(0.2))
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning).a11y_hidden())
            .child(text(count.to_string()).font(TEXT_XS_SEMIBOLD).color(c.warning).a11y_hidden()),
    )
}

/// `RAIL_STATUS_DOT_CLASS`: the dot fill of a live state; running is a spinner, idle has none.
#[must_use]
pub fn status_dot_fill(t: &Tokens, state: LiveState) -> Option<Color> {
    match state {
        LiveState::NeedsYou => Some(t.colors.warning),
        LiveState::Done => Some(t.colors.primary),
        LiveState::Running | LiveState::Idle => None,
    }
}

/// `ChatRowTrail variant="rail"`: the running spinner, the needs-you (amber) or finished (blue)
/// dot, or the short age.
pub fn rail_chat_trail(t: &Tokens, state: LiveState, age: &str, open: bool) -> El {
    if state == LiveState::Running {
        return row()
            .shrink()
            .items_center()
            .child(Spinner::new().size(12.0).label("Running").build(t.colors.primary, false));
    }
    match status_dot_fill(t, state) {
        Some(fill) => dot_slot(fill, 6.0),
        // The open row is brighter, so its age comes up a step to stay readable on it.
        None => text(age.to_owned()).font(TEXT_XS).color(super::age_ink(t, open)).single_line(),
    }
}

/// `RailChatStatusDot`: the collapsed rail's status on a chat icon's bottom-right corner, where
/// the trail is hidden. A 10 px rail-coloured disc holding an 8 px spinner while a turn runs,
/// else the 6 px needs-you or finished dot ringed in the rail colour; None when idle. Keyed
/// `rail-chat-status-<state>`; decorative, since the row's accessible name says the state.
#[must_use]
pub fn chat_status_dot(t: &Tokens, state: LiveState, still: bool) -> Option<El> {
    let c = &t.colors;
    if state == LiveState::Running {
        return Some(
            row()
                .key("rail-chat-status-running")
                .absolute(8.0, 8.0)
                .size(10.0, 10.0)
                .radius(5.0)
                .center()
                .fill(c.rail_ground)
                .a11y_hidden()
                .child(Spinner::new().size(8.0).decorative().build(c.primary, still)),
        );
    }
    let fill = status_dot_fill(t, state)?;
    let name = if state == LiveState::NeedsYou { "needs-you" } else { "done" };
    // The 1.5 px ring in the rail colour keeps the dot apart from the glyph.
    Some(
        el().key(format!("rail-chat-status-{name}"))
            .absolute(8.5, 8.5)
            .size(9.0, 9.0)
            .radius(4.5)
            .fill(fill)
            .border(1.5, c.rail_ground)
            .a11y_hidden(),
    )
}

/// `ChatRowTrail` (the phone drawer's `RecentsStatus`): the running spinner, the "Needs you"
/// pill, or the "New" mark; nothing when idle.
pub fn phone_chat_status(t: &Tokens, state: LiveState) -> Option<El> {
    let c = &t.colors;
    match state {
        LiveState::Running => Some(Spinner::new().size(14.0).label("Running").build(c.primary, false)),
        LiveState::NeedsYou => Some(
            row()
                .shrink()
                .gap(4.0)
                .px(6.0)
                .items_center()
                .radius(6.0)
                .fill(c.warning.alpha(0.1))
                .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning).a11y_hidden())
                .child(text("Needs you").font(TEXT_TOUCH_MEDIUM).color(c.warning).single_line()),
        ),
        LiveState::Done => Some(
            row()
                .shrink()
                .gap(4.0)
                .items_center()
                .help("New activity")
                .child(el().size(6.0, 6.0).radius(3.0).fill(c.foreground).a11y_hidden())
                .child(text("New").font(TEXT_TOUCH_MEDIUM).color(c.foreground).single_line()),
        ),
        LiveState::Idle => None,
    }
}

/// The row surface a stack's cutout discs take: `rest`, and `hovered` while the row's
/// `hover_group` is under the pointer (drawn without a commit).
#[derive(Clone, Copy)]
pub struct Cutout {
    pub rest: Color,
    pub hovered: Option<Color>,
}

impl From<Color> for Cutout {
    fn from(rest: Color) -> Self {
        Cutout { rest, hovered: None }
    }
}

/// `RailAgentStack`: the agents of a multi-agent chat inside the 14 px box. `glyph(i, size)`
/// draws agent `i` at `size`; each glyph in front of another sits on a `cutout` disc of the
/// row's surface. Six or more show the first four and "+N" after the box, except on the
/// collapsed rail. `overflow_px` is the "+N" text size (15 on the phone). The accessible name
/// counts every agent.
pub fn agent_stack(t: &Tokens, total: usize, collapsed: bool, overflow_px: f32, cutout: impl Into<Cutout>, glyph: impl Fn(usize, f32) -> El) -> El {
    let cutout = cutout.into();
    let shown = if total > STACK_MAX { 4 } else { total };
    let (size, slots) = stack_layout(shown);
    let mut boxed = el().size(14.0, 14.0).shrink();
    for (i, (x, y)) in slots.iter().copied().take(shown).enumerate() {
        if i > 0 {
            let disc = |fill: Color| el().absolute(x - 1.0, y - 1.0).size(size + 2.0, size + 2.0).radius(size / 2.0 + 1.0).fill(fill).a11y_hidden();
            boxed = boxed.child(disc(cutout.rest));
            if let Some(hovered) = cutout.hovered.filter(|h| *h != cutout.rest) {
                boxed = boxed.child(disc(hovered).group_opacity(0.0, 1.0));
            }
        }
        boxed = boxed.child(row().absolute(x, y).size(size, size).center().child(glyph(i, size)));
    }
    let overflow = if collapsed { 0 } else { total - shown };
    let mut stack = row()
        .key("rail-agent-stack")
        .role("img")
        .label(format!("Conversation agents, {total} total"))
        .shrink()
        .gap(2.0)
        .items_center()
        .child(boxed);
    if overflow > 0 {
        stack = stack.child(
            text(format!("+{overflow}"))
                .font(if overflow_px > XS { TEXT_TOUCH } else { TEXT_XS })
                .color(t.colors.muted_foreground)
                .single_line()
                .a11y_hidden(),
        );
    }
    stack
}

#[cfg(test)]
#[path = "rail_marks_tests.rs"]
mod tests;
