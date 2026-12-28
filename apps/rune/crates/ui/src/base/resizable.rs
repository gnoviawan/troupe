//! `ResizableHandle` (`components/ui/resizable.tsx`): the 1 px `border` line between two panels,
//! with an optional grip. Panel sizes are the caller's state; the handle reports drags through
//! the `on_drag` the caller adds, and keyboard steps through [`resizable_handle_keys`].
//!
//! [`resizable_handle_with`] takes both: its line draws 1 px but takes the pointer across a
//! [`STRIP`]-wide band centred on it ([`STRIP_COARSE`] on a coarse pointer), as React's
//! `after:w-1` strip does, without moving the panels either side. (Rune has no hit slop, so the
//! band's strips need the drag handler themselves; a handle built by [`resizable_handle`], whose
//! drag the caller adds afterwards, takes the pointer on its 1 px line only.)

use rune::{Cursor, Drag, El, Key, KeyEvent, Tx, el, icon, row};
use theme::Tokens;

use crate::base::panel_styles::reach_with;
use crate::pointer::coarse;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResizableDirection {
    #[default]
    Horizontal,
    Vertical,
}

/// The band across the line that takes a drag on a fine pointer, in points.
pub const STRIP: f32 = 8.0;
/// The band on a coarse pointer.
pub const STRIP_COARSE: f32 = 16.0;
/// How far one arrow key moves the handle, in points.
pub const KEY_STEP: f32 = 10.0;

/// The handle's accessible name.
pub const LABEL: &str = "Resize panels";

/// The resize cursor over a handle laid out in `direction`: a column resize across a line
/// between columns, a row resize across a line between rows.
pub fn resize_cursor(direction: ResizableDirection) -> Cursor {
    match direction {
        ResizableDirection::Horizontal => Cursor::ResizeColumn,
        ResizableDirection::Vertical => Cursor::ResizeRow,
    }
}

/// The width of the band that takes the pointer across the line, for the current pointer.
pub fn strip_width() -> f32 {
    if coarse() { STRIP_COARSE } else { STRIP }
}

/// The divider between panels laid out in `direction`; `with_handle` adds the grip.
pub fn resizable_handle(t: &Tokens, direction: ResizableDirection, with_handle: bool) -> El {
    let c = &t.colors;
    let line = el()
        .fill(c.border)
        .role("separator")
        .label(LABEL)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .cursor(resize_cursor(direction));
    // `aria-orientation` names the line, not the layout: a line between columns stands upright.
    let line = match direction {
        ResizableDirection::Horizontal => line.w(1.0).h_full().orientation(rune::Orientation::Vertical),
        ResizableDirection::Vertical => line.h(1.0).w_full().orientation(rune::Orientation::Horizontal),
    };
    if !with_handle {
        return line;
    }
    let grip = theme::icons::named("GripVertical").expect("bundled icon");
    // `[&[data-panel-group-direction=vertical]>div]:rotate-90`: across a horizontal line the
    // grip lies on its side, its dots running along the line.
    let (w, h, turn) = match direction {
        ResizableDirection::Horizontal => (12.0, 16.0, 0.0),
        ResizableDirection::Vertical => (16.0, 12.0, std::f32::consts::FRAC_PI_2),
    };
    line.center().child(
        row()
            .w(w)
            .h(h)
            .center()
            .radius(2.0)
            .border(1.0, c.border)
            .fill(c.border)
            .child(icon(grip, 10.0).color(c.foreground).icon_rotation(turn)),
    )
}

/// The step a key press asks of a handle laid out in `direction`: a plain arrow's
/// [`key_step`]; None when a modifier is held, so ⌘/Ctrl/⌥/⇧ + arrow chords stay with whatever
/// shortcut owns them.
pub fn key_event_step(direction: ResizableDirection, k: &KeyEvent) -> Option<f32> {
    let m = &k.mods;
    if m.shift || m.cmd || m.alt || m.ctrl || m.logo {
        return None;
    }
    key_step(direction, &k.key)
}

/// The step an arrow key asks of a handle laid out in `direction`: `-KEY_STEP` toward the start
/// (← across columns, ↑ across rows), `KEY_STEP` toward the end, None for any other key.
pub fn key_step(direction: ResizableDirection, key: &Key) -> Option<f32> {
    match (direction, key) {
        (ResizableDirection::Horizontal, Key::Left) | (ResizableDirection::Vertical, Key::Up) => Some(-KEY_STEP),
        (ResizableDirection::Horizontal, Key::Right) | (ResizableDirection::Vertical, Key::Down) => Some(KEY_STEP),
        _ => None,
    }
}

/// `handle` that steps by keyboard: while it has focus, a plain ←/→ (↑/↓ when `Vertical`)
/// calls `on_step(state, ±KEY_STEP)`, as react-resizable-panels' handle does.
fn with_keys<S: 'static>(handle: El, direction: ResizableDirection, on_step: impl Fn(&mut S, f32) + 'static) -> El {
    handle.on_key(move |s: &mut S, k: &KeyEvent, _: &mut Tx| match key_event_step(direction, k) {
        Some(d) => {
            on_step(s, d);
            true
        }
        None => false,
    })
}

/// [`resizable_handle`] that moves by keyboard too: while it has focus, ←/→ (↑/↓ when
/// `Vertical`) call `on_step(state, ±KEY_STEP)`, as react-resizable-panels' handle does.
pub fn resizable_handle_keys<S: 'static>(
    t: &Tokens,
    direction: ResizableDirection,
    with_handle: bool,
    on_step: impl Fn(&mut S, f32) + 'static,
) -> El {
    with_keys(resizable_handle(t, direction, with_handle), direction, on_step)
}

/// [`resizable_handle_keys`] whose drags go to `on_drag` across the whole [`strip_width`] band
/// round the line, not just the 1 px line.
pub fn resizable_handle_with<S: 'static>(
    t: &Tokens,
    direction: ResizableDirection,
    with_handle: bool,
    on_drag: impl Fn(&mut S, &mut Drag, &mut Tx) + Clone + 'static,
    on_step: impl Fn(&mut S, f32) + 'static,
) -> El {
    let strip = strip_width();
    let (w, h, min_w, min_h) = match direction {
        ResizableDirection::Horizontal => (1.0, 0.0, strip, 0.0),
        ResizableDirection::Vertical => (0.0, 1.0, 0.0, strip),
    };
    let strip_drag = on_drag.clone();
    let line = reach_with(resizable_handle(t, direction, with_handle), w, h, min_w, min_h, move |s| {
        let f = strip_drag.clone();
        s.cursor(resize_cursor(direction)).on_drag(move |st: &mut S, d: &mut Drag, tx: &mut Tx| f(st, d, tx))
    })
    .on_drag(move |st: &mut S, d: &mut Drag, tx: &mut Tx| on_drag(st, d, tx));
    with_keys(line, direction, on_step)
}

#[cfg(test)]
#[path = "resizable_tests.rs"]
mod tests;
