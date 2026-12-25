//! Motion helpers on the theme's tokens, so call sites read `--duration-*` and `--ease-*` rather
//! than typing them, and one place answers reduced motion.

use rune::{Anim, Curve, Easing};
use theme::Tokens;

pub use crate::base::shimmer_text::reduced_motion;

/// A tween of `ms` milliseconds on a cubic-bezier token (`t.easings.*`).
pub fn tween(ms: f32, ease: [f32; 4]) -> Curve {
    Curve::tween((ms / 1000.0).max(0.001), Easing::cubic(ease[0], ease[1], ease[2], ease[3]))
}

/// The rail and the side panel opening (`panel-motion.ts`), in milliseconds.
const PANEL_IN_MS: f32 = 200.0;
/// The side panel closing.
const PANEL_OUT_MS: f32 = 150.0;

/// The curves a shell panel opens and closes on.
pub fn panel(t: &Tokens) -> (Curve, Curve) {
    (tween(PANEL_IN_MS, t.easings.ease_out), tween(PANEL_OUT_MS, t.easings.ease_out))
}

/// What the rest of the shell moves on while a panel opens or closes, for `Tx::motion_curve`.
pub fn panel_layout(t: &Tokens, opening: bool) -> Anim {
    if reduced_motion() {
        return Anim::INSTANT;
    }
    let (enter, exit) = panel(t);
    if opening { enter.into() } else { exit.into() }
}

/// `--duration-quick` on `--ease-out`: hover, press, colour and closes.
pub fn quick(t: &Tokens) -> Curve {
    tween(t.numbers.duration_quick, t.easings.ease_out)
}

/// `--duration-fast` on `--ease-out`: things the user opens.
pub fn fast(t: &Tokens) -> Curve {
    tween(t.numbers.duration_fast, t.easings.ease_out)
}
