//! The app's scroll bar and `ScrollArea` (`components/ui/scroll-area.tsx`). [`ThinBar::thin_bar`]
//! puts the bar on any viewport: a 3 px thumb over the viewport's end edge, there whenever the
//! content overflows, 7 px and a step stronger under the pointer. It takes no room from the
//! content, and a press beside the thumb goes to what is under it. [`scroll_area`] is a clipped
//! viewport that has it, the common case; React's area also draws a horizontal bar, which
//! [`scroll_area_xy`] adds for content wider than the viewport. The caller bounds the height.

use std::sync::LazyLock;

use rune::{Color, El, ScrollSpec, col};
use rune_kit::{ScrollBar, ScrollBarStyle};
use theme::Tokens;

/// The thumb's thickness at rest, and under the pointer or held.
pub const THUMB: f32 = 3.0;
pub const THUMB_HOVER: f32 = 7.0;
/// How wide the edge is that takes the pointer (the thumb sits 1 px in from it).
const STRIP: f32 = 9.0;

fn bar(t: &Tokens) -> ScrollBarStyle {
    // The kit's own bar, for its short spring as the thumb widens; only its colours follow the theme.
    static BASE: LazyLock<ScrollBarStyle> = LazyLock::new(|| {
        ScrollBarStyle::neutral(true).webkit_parts(STRIP, 1.0, 4.0).width(THUMB).hover_width(THUMB_HOVER).thumb_only().always_visible()
    });
    let (ink, n) = (t.colors.foreground, &t.numbers);
    BASE.thumb(ink.alpha(n.scrollbar_thumb_alpha))
        .thumb_hover(ink.alpha(n.scrollbar_thumb_hover_alpha))
        .thumb_press(ink.alpha(n.scrollbar_thumb_active_alpha))
}

/// The app's scroll bar on a viewport that scrolls down.
pub trait ThinBar {
    /// This viewport with the thin bar over its end edge. Call it last: it returns the box that
    /// holds the viewport and the bar, sized and placed as the viewport was, so a child added
    /// after it is not in the scrolled content.
    #[track_caller]
    fn thin_bar(self, t: &Tokens) -> El;

    /// [`ThinBar::thin_bar`] `inset` points further in, past what covers the viewport's end edge
    /// and takes its presses (a resize handle).
    #[track_caller]
    fn thin_bar_inset(self, t: &Tokens, inset: f32) -> El;

    /// The same tree with no bar to see or press, for a viewport that shows one only in some
    /// states: adding and removing the box would mount the content again.
    #[track_caller]
    fn no_bar(self) -> El;
}

impl ThinBar for El {
    #[track_caller]
    fn thin_bar(self, t: &Tokens) -> El {
        self.scroll_bar_styled(bar(t))
    }

    #[track_caller]
    fn thin_bar_inset(self, t: &Tokens, inset: f32) -> El {
        // `webkit_parts` sets the thumb's widths from its border, so they are given again.
        self.scroll_bar_styled(bar(t).webkit_parts(STRIP + inset, 1.0 + inset, 4.0).width(THUMB).hover_width(THUMB_HOVER))
    }

    #[track_caller]
    fn no_bar(self) -> El {
        let clear = Color::TRANSPARENT;
        self.scroll_bar_styled(ScrollBarStyle::native(clear, clear).webkit_parts(1.0, 0.0, 0.0).inside().thumb_only())
    }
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
    viewport.thin_bar(t)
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
