//! The "Session Interrupted" overlay over a terminal whose process exited
//! (`ConnectedTerminal.tsx`, `isCrashed`): a blurred scrim over the pane and a card with the
//! warning, the explanation, "Reconnect Session" and the terminal's reference.

use rune::{El, Tx, col, el, icon, row, text};
use theme::Tokens;

use crate::base::button::{Button, ButtonSize};
use crate::type_::{mono, sans};

pub const TITLE: &str = "Session Interrupted";
pub const EYEBROW: &str = "Terminal pane exception";
pub const BADGE: &str = "Critical error";
pub const BODY: &str = "The terminal process exited unexpectedly. This usually happens if the shell crashes or the PTY is killed by the OS.";
pub const RECONNECT: &str = "Reconnect Session";

/// The reference line: `REF::` and the terminal id's first eight characters.
pub fn reference(id: &str) -> String {
    format!("REF::{}", id.chars().take(8).collect::<String>())
}

/// The overlay over terminal `id`'s pane. `wide` lays the card out in React's `md` columns:
/// the badge left of the text, divided by a rule; otherwise they stack and center.
pub fn interrupted<S: 'static>(t: &'static Tokens, id: &str, wide: bool, reconnect: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    let c = &t.colors;
    let warning = theme::icons::named("AlertTriangle").unwrap_or(&theme::icons::X);
    let badge = col()
        .items_center()
        .justify_center()
        .gap(12.0)
        .child(el().w(80.0).h(80.0).radius(16.0).fill(c.destructive.alpha(0.1)).center().child(icon(warning, 40.0).color(c.destructive)))
        .child(text(BADGE).font(sans(12.0, 500.0, 16.0)).color(c.destructive));
    let badge = if wide {
        badge.w(140.0).pr(24.0).border_sides([0.0, 1.0, 0.0, 0.0], c.border.alpha(0.5))
    } else {
        badge.w_full().pb(24.0).border_sides([0.0, 0.0, 1.0, 0.0], c.border.alpha(0.5))
    };
    let refresh = theme::icons::named("RefreshCcw").unwrap_or(&theme::icons::X);
    let button = Button::new(RECONNECT).size(ButtonSize::Sm).icon(refresh).build(t).key(format!("terminal-reconnect-{id}")).on_press_tx(reconnect);
    let actions = row()
        .items_center()
        .gap(16.0)
        .child(button)
        .child(el().w(1.0).h(32.0).mx(8.0).fill(c.border.alpha(0.5)))
        .child(text(reference(id)).font(mono(10.0, 400.0, 14.0)).color(c.muted_foreground.alpha(0.6)));
    let mut title = sans(if wide { 30.0 } else { 24.0 }, 700.0, if wide { 36.0 } else { 32.0 });
    title.tracking = -0.05 * title.size;
    let copy = col()
        .grow(1.0)
        .min_w(0.0)
        .justify_center()
        .child(text(EYEBROW).font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground).mb(4.0))
        .child(text(TITLE).font(title).color(c.foreground).role("heading").mb(12.0))
        .child(text(BODY).font(sans(if wide { 16.0 } else { 14.0 }, 400.0, if wide { 26.0 } else { 22.75 })).color(c.muted_foreground).wrap().mb(32.0))
        .child(actions);
    let copy = if wide { copy } else { copy.items_center() };
    let body = if wide { row().gap(24.0).child(badge).child(copy) } else { col().gap(24.0).child(badge).child(copy) };
    let card = col()
        .key(format!("terminal-interrupted-card-{id}"))
        .w_full()
        .max_w(672.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(c.card.alpha(0.95))
        .border(1.0, c.border.alpha(0.5))
        .child(el().w_full().h(4.0).fill(c.destructive))
        .child(body.padding(32.0).pt(28.0));
    let card = crate::paint::shadows(card, &t.shadows.elevation_2xl);
    col()
        .key(format!("terminal-interrupted-{id}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(c.background.alpha(0.4))
        .backdrop_blur(12.0)
        .center()
        .padding(if wide { 32.0 } else { 16.0 })
        .child(card)
}
