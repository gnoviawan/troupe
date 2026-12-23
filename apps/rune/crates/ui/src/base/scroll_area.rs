//! `ScrollArea` (`components/ui/scroll-area.tsx`): a clipped viewport with Radix's thin `muted`
//! pill thumb over its edge (a 10 px gutter, a 1 px transparent border on its inner side and
//! 1 px padding: a 7 px thumb). [`scroll_area`] scrolls vertically, the common case; React's
//! area also draws a horizontal bar, which [`scroll_area_xy`] adds for content wider than the
//! viewport. The caller bounds the height.

use rune::{El, ScrollSpec, col};
use rune_kit::{ScrollBar, ScrollBarStyle};
use theme::Tokens;

/// The thumb's thickness: `w-2.5` less the 1 px border and 1 px padding either side.
pub const THUMB: f32 = 7.0;

fn bar(t: &Tokens) -> ScrollBarStyle {
    ScrollBarStyle::native(t.colors.muted, t.colors.muted).width(THUMB).hover_width(THUMB)
}

/// A list's bar: a 3 px thumb a point in from the edge, clear of the rows' own buttons, over the list's own edge that stays up while there is more, for a
/// list cut off at a fixed height with no other sign that it goes on (the agents tray).
#[track_caller]
pub fn list_bar(t: &Tokens, viewport: El) -> El {
    let c = &t.colors;
    viewport.scroll_bar_styled(ScrollBarStyle::native(c.disabled_foreground, c.muted_foreground).webkit_parts(5.0, 1.0, 4.0).inside().always_visible())
}

/// `content` in a vertical viewport keyed `key`. The bar keeps its state per call site, as
/// rune-kit's bars do.
#[track_caller]
pub fn scroll_area(t: &Tokens, key: &str, content: El) -> El {
    let viewport = col()
        .key(key.to_owned())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(content);
    viewport.scroll_bar_styled(bar(t))
}

/// [`scroll_area`] that scrolls both ways, with the horizontal bar along its bottom edge.
#[track_caller]
pub fn scroll_area_xy(t: &Tokens, key: &str, content: El) -> El {
    let viewport = col()
        .key(key.to_owned())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        .child(content);
    let style = bar(t);
    viewport.scroll_bars_xy_styled(style, style.horizontal())
}
