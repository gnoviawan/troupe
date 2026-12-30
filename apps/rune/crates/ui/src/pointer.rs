//! The window's primary pointer: coarse (a finger) or fine (a mouse, a pen). The web client
//! reads `@media (pointer: coarse)`; the app sets this at the top of each build (`sync_coarse`)
//! from `Cx::touch_controls`, which reads that query on the web and the primary pointer natively,
//! and a component reads it where React writes a `pointer-coarse:` class. Never the window
//! width: a narrow window can have a mouse. A flag rather than a parameter for the reason `sync_reduced_motion`
//! is one: most callers have no `Cx`.
//!
//! [`hit_area`] grows what a finger can reach without moving anything: the hit box is larger
//! than the visual by negative margins, as React's `after:-inset-*` pseudo-elements are.

use std::cell::Cell;

use rune::{El, row};

thread_local! {
    static COARSE: Cell<bool> = const { Cell::new(false) };
}

/// The primary pointer is a finger. The app calls this before building its view.
pub fn sync_coarse(on: bool) {
    COARSE.with(|c| c.set(on));
}

/// The primary pointer is coarse: touch targets are 44 points, hover is not relied on.
pub fn coarse() -> bool {
    COARSE.with(Cell::get)
}

/// The touch-target floor on a coarse pointer, in points (WCAG 2.5.5, DESIGN.md).
pub const TOUCH_TARGET: f32 = 44.0;

/// `visual` (drawn `w`×`h`) inside an invisible box at least `min_w`×`min_h`, centred on it. The
/// outer box keeps the visual's layout footprint (negative margins), so neighbours don't move;
/// put the role, label, focus and handlers on the returned element. A visual already as large
/// as the box is returned unchanged.
pub fn hit_area(visual: El, w: f32, h: f32, min_w: f32, min_h: f32) -> El {
    let (out_w, out_h) = (min_w.max(w), min_h.max(h));
    if out_w <= w && out_h <= h {
        return visual;
    }
    let (dx, dy) = ((out_w - w) / 2.0, (out_h - h) / 2.0);
    row().w(out_w).h(out_h).ml(-dx).mr(-dx).mt(-dy).mb(-dy).items_center().justify_center().child(visual)
}
