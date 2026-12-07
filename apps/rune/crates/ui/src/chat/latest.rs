//! `MessageScrollerButton`: the round "Scroll to latest" arrow over the transcript's bottom while
//! the reader is scrolled up, badged with how many rows arrived since they left the end
//! (`newCount`, capped at "99+") and pinged while any did.

use rune::{El, LoopSpec, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::{Reader, Row, scroll_key};
use crate::paint::{PILL, shadows};
use crate::type_::sans;

impl Reader {
    /// `newCount`: rows that arrived since the reader last sat at the live edge. At the edge
    /// everything is seen (`if (pinned) setSeenCount(itemCount)`). React counts timeline items;
    /// a page of older rows loaded above while scrolled up is not new, so the seen count moves
    /// by however far the first row seen then moved down.
    pub fn unseen_rows(&self, session_id: &str, rows: &[Row], away: bool) -> usize {
        let first = rows.first().map_or("", |r| r.key.as_str());
        let mut seen = self.seen.borrow_mut();
        if !away {
            seen.insert(session_id.to_owned(), (rows.len(), first.to_owned()));
            return 0;
        }
        let Some((count, first_seen)) = seen.get_mut(session_id) else {
            seen.insert(session_id.to_owned(), (rows.len(), first.to_owned()));
            return 0;
        };
        if first_seen != first
            && let Some(shift) = rows.iter().position(|r| r.key == *first_seen)
        {
            *count += shift;
            *first_seen = first.to_owned();
        }
        rows.len().saturating_sub(*count)
    }
}

/// The badge text: the count, or "99+" past 99.
pub fn badge_text(count: usize) -> String {
    if count > 99 { "99+".to_owned() } else { count.to_string() }
}

/// The button's spoken name (`sr-only`): "Scroll to latest (N new)" while rows are unread.
pub fn label(count: usize) -> String {
    if count > 0 { format!("Scroll to latest ({count} new)") } else { "Scroll to latest".to_owned() }
}

/// One `animate-ping` lap (`1s`).
const PING_PERIOD: f64 = 1.0;
/// The arrow's size (`size-10` on a desktop pointer).
const SIZE: f32 = 40.0;

pub(super) fn scroll_to_latest<S: 'static>(t: &'static Tokens, session_id: &str, unseen: usize) -> El {
    let c = &t.colors;
    let target = scroll_key(session_id);
    let has_new = unseen > 0;
    let button = row()
        .key(format!("chat-latest-{session_id}"))
        .role("button")
        .label(label(unseen))
        .size(SIZE, SIZE)
        .center()
        .radius(PILL)
        // `border-foreground/40` while rows are unread.
        .border(1.0, if has_new { c.foreground.alpha(0.4) } else { c.border })
        .fill(c.background)
        .hover(c.muted)
        .focusable(true)
        .child(icon(&i::ARROW_DOWN, 16.0).color(c.foreground))
        .on_press_tx(move |_s: &mut S, tx: &mut rune::Tx| tx.scroll_to_bottom(target.clone()));
    let mut stack = el().size(SIZE, SIZE);
    if has_new {
        // `animate-ping rounded-full bg-foreground/30`, under the button.
        stack = stack.child(
            el().key(format!("chat-latest-ping-{session_id}"))
                .size(SIZE, SIZE)
                .radius(PILL)
                .fill(c.foreground.alpha(0.3))
                .pin(Some(0.0), Some(0.0), None, None)
                .a11y_hidden()
                .looping(LoopSpec::opacity(PING_PERIOD, 0.0, 0.0, 1.0)),
        );
    }
    stack = stack.child(shadows(button, &t.shadows.shadow_control));
    if has_new {
        // `-top-1.5 left-1/2 rounded-full bg-foreground px-1.5 text-3xs font-semibold tabular-nums`.
        let badge = row()
            .key(format!("chat-latest-badge-{session_id}"))
            .px(6.0)
            .radius(PILL)
            .fill(c.foreground)
            .a11y_hidden()
            .child(text(badge_text(unseen)).font(sans(10.0, 600.0, 14.0)).color(c.background).single_line());
        stack = stack.child(row().w_full().justify_center().pin(Some(0.0), Some(-6.0), Some(0.0), None).child(badge));
    }
    row().w_full().justify_center().pin(Some(0.0), None, Some(0.0), Some(16.0)).child(stack)
}
