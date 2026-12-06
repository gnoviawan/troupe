//! The tab strip's horizontal scroll viewport. Rune's `scroll_x` hands a mostly-vertical wheel
//! to the vertical viewport around it, and a tab bar has none, so a plain mouse wheel over
//! overflowing tabs did nothing. `WorkspaceTabBar` turns `deltaY` into `scrollLeft`; this
//! does the same.
use std::cell::Cell;
use std::rc::Rc;

use rune::{El, ScrollPos, Tx, WheelEvent, row};

/// Width of the fade on an edge with tabs hidden past it (`WorkspaceTabBar`'s `w-8` gradient).
const EDGE_FADE: f32 = 32.0;

/// The viewport keyed `key` over the tab `list`.
pub(super) fn tab_scroll<S: 'static>(key: String, list: El) -> El {
    let pos = Rc::new(Cell::new(ScrollPos::default()));
    let seen = Rc::clone(&pos);
    let target = key.clone();
    row()
        .key(key)
        .shrink()
        .min_w(0.0)
        .h_full()
        .scroll_x()
        .scroll_edge_fade(EDGE_FADE)
        .scroll_margin(EDGE_FADE)
        .on_scroll_offset(move |at| seen.set(at))
        .on_wheel(move |_: &mut S, e: WheelEvent, tx: &mut Tx| {
            let mut at = pos.get();
            let Some(x) = wheel_target(at.offset[0], at.max[0], &e) else { return false };
            tx.scroll_to_x(target.clone(), x);
            // Deltas that land before the next frame reports the offset build on this one.
            at.offset[0] = x;
            pos.set(at);
            true
        })
        .child(list)
}

/// Where a wheel over the strip scrolls it to, from `offset` out of `max`: a mostly-vertical
/// delta moves it as far as the wheel turned, down scrolling right. None leaves the wheel to
/// Rune: a horizontal delta (Shift with a wheel, a sideways swipe) it already scrolls, a
/// modified one (Ctrl zooms), and a strip that doesn't overflow.
pub(super) fn wheel_target(offset: f32, max: f32, e: &WheelEvent) -> Option<f32> {
    if max <= 0.0 || e.dy.abs() <= e.dx.abs() || e.mods.cmd || e.mods.ctrl || e.mods.alt {
        return None;
    }
    Some((offset - e.dy).clamp(0.0, max))
}
