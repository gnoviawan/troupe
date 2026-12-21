//! `IconSwap` (`components/ui/icon-swap.tsx`): a 14 px slot that cross-fades between glyphs
//! keyed by state, scaling from .96. The old glyph leaves first, in 120 ms on `easeIn`; the new
//! one waits for it (`AnimatePresence mode="wait"`) and enters in 200 ms on `--ease-drawer`.
//! Reduced motion replaces the glyph at once.

use rune::{Curve, El, Icon, Transition, icon, row};

use crate::motion::reduced_motion;

/// `ICON_ENTER`: 200 ms on `[0.32, 0.72, 0, 1]` (`--ease-drawer`).
pub const ENTER_S: f32 = 0.2;
/// `ICON_EXIT`: 120 ms on framer-motion's `easeIn`.
pub const EXIT_S: f32 = 0.12;
const EASE_DRAWER: [f32; 4] = [0.32, 0.72, 0.0, 1.0];
const EASE_IN: [f32; 4] = [0.42, 0.0, 1.0, 1.0];

fn curve(secs: f32, e: [f32; 4]) -> Curve {
    crate::motion::tween(secs * 1000.0, e)
}

/// The glyph for the current state, in a square slot of `size`. `key` changes with the state,
/// so Rune's presence runs the old glyph's exit and the new one's entrance.
pub fn icon_swap(glyph: &'static Icon, key: &str, size: f32, ink: rune::Color) -> El {
    icon_swap_hover(glyph, key, size, ink, None)
}

/// `icon_swap` whose resting glyph brightens to `hover` inside its hover group, as a bare icon
/// in an `IconActionButton` does.
pub fn icon_swap_hover(glyph: &'static Icon, key: &str, size: f32, ink: rune::Color, hover: Option<rune::Color>) -> El {
    let mut glyph = icon(glyph, size).color(ink).key(format!("icon-swap/{key}"));
    glyph = if reduced_motion() {
        // The new glyph replaces the old one at once: no scale, no fade.
        glyph.transition(Transition::none())
    } else {
        // `mode="wait"`: the entrance holds until the exit has run.
        glyph
            .transition(Transition::scale(0.96))
            .transition_motion(curve(ENTER_S, EASE_DRAWER), curve(EXIT_S, EASE_IN))
            .enter_delay(EXIT_S)
    };
    if let Some(hover) = hover {
        glyph = glyph.group_color(hover);
    }
    row().w(size).h(size).center().child(glyph)
}
