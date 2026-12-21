//! `MessageScrollerButton`: the round "Scroll to latest" arrow over the transcript's bottom
//! while the reader is scrolled up, with `MessageScroller`'s unread count (`newCount`): the
//! rows that arrived since the reader last sat at the end, as a badge capped at "99+", a ping
//! and "Scroll to latest (N new)" as its name.

use rune::{El, LoopSpec, el, row, text};
use theme::Tokens;
use theme::icons as i;

use super::{Reader, scroll_key};
use crate::paint::PILL;
use crate::type_::TEXT_XS_SEMIBOLD;

impl Reader {
    /// `newCount` for a transcript of `count` rows: while it shows its end every row is seen
    /// (`if (pinned) setSeenCount(itemCount)`), so 0; scrolled up, the rows past the count
    /// seen last at the end.
    pub fn new_rows(&self, session_id: &str, count: usize) -> usize {
        let mut seen = self.seen.borrow_mut();
        if !self.is_away(session_id) {
            seen.insert(session_id.to_owned(), count);
            return 0;
        }
        count.saturating_sub(*seen.entry(session_id.to_owned()).or_insert(count))
    }
}

/// The button's accessible name.
#[must_use]
pub fn label(new: usize) -> String {
    if new > 0 { format!("Scroll to latest ({new} new)") } else { "Scroll to latest".to_owned() }
}

/// The badge's text: the count, capped at "99+".
#[must_use]
pub fn badge(new: usize) -> String {
    if new > 99 { "99+".to_owned() } else { new.to_string() }
}

/// `animate-ping`'s beat: once a second, forever. Reduced motion (`motion-reduce:animate-none`):
/// none, so the disc sits still behind the arrow.
#[must_use]
pub(crate) fn ping_loop(reduced: bool) -> Option<LoopSpec> {
    (!reduced).then(|| LoopSpec::opacity(1.0, 0.0, 0.0, 1.0))
}

/// The `foreground/30` disc behind the arrow while rows are unread; it beats unless `reduced`.
fn ping(t: &Tokens, reduced: bool) -> El {
    let disc = el()
        .size(40.0, 40.0)
        .radius(PILL)
        .fill(t.colors.foreground.alpha(0.3))
        .pin(Some(0.0), Some(0.0), None, None)
        .a11y_hidden();
    match ping_loop(reduced) {
        Some(beat) => disc.looping(beat),
        None => disc,
    }
}

/// The arrow; `new` rows arrived since the reader left the end.
pub fn scroll_to_latest<S: 'static>(t: &'static Tokens, session_id: &str, new: usize) -> El {
    let c = &t.colors;
    let target = scroll_key(session_id);
    let has_new = new > 0;
    // `Button variant="secondary" size="icon-sm"` made round on the page's own fill, with a
    // border that firms up while rows are unread.
    let button = crate::Button::icon_only(&i::ARROW_DOWN, label(new), crate::ButtonSize::IconSm)
        .variant(crate::ButtonVariant::Secondary)
        .side(40.0)
        .round()
        .fill(c.background)
        .build(t)
        .border(1.0, if has_new { c.foreground.alpha(0.4) } else { c.border })
        .key(format!("chat-latest-{session_id}"))
        .on_press(move |_s: &mut S, tx: &mut rune::Tx| tx.scroll_to_bottom(target.clone()));
    let mut holder = el().key(format!("chat-latest-holder-{session_id}")).size(40.0, 40.0);
    if has_new {
        holder = holder.child(ping(t, crate::motion::reduced_motion()));
    }
    holder = holder.child(button.pin(Some(0.0), Some(0.0), None, None));
    if has_new {
        holder = holder.child(
            row()
                .w_full()
                .justify_center()
                .pin(Some(0.0), Some(-6.0), Some(0.0), None)
                .a11y_hidden()
                .child(
                    row()
                        .key(format!("chat-latest-badge-{session_id}"))
                        .px(6.0)
                        .radius(PILL)
                        .fill(c.foreground)
                        .child(text(badge(new)).key(format!("chat-latest-count-{session_id}")).font(TEXT_XS_SEMIBOLD).color(c.background)),
                ),
        );
    }
    row().w_full().justify_center().pin(Some(0.0), None, Some(0.0), Some(16.0)).child(holder)
}

#[cfg(test)]
#[path = "latest_tests.rs"]
mod tests;
