//! Motion helpers on the theme's tokens, so call sites read `--duration-*` and `--ease-*` rather
//! than typing them, and one place answers reduced motion.

use rune::{Curve, Easing};
use theme::Tokens;

pub use crate::base::shimmer_text::reduced_motion;

/// A tween of `ms` milliseconds on a cubic-bezier token (`t.easings.*`).
pub fn tween(ms: f32, ease: [f32; 4]) -> Curve {
    Curve::tween((ms / 1000.0).max(0.001), Easing::cubic(ease[0], ease[1], ease[2], ease[3]))
}

/// `--duration-quick` on `--ease-out`: hover, press, colour and closes.
pub fn quick(t: &Tokens) -> Curve {
    tween(t.numbers.duration_quick, t.easings.ease_out)
}

/// `--duration-fast` on `--ease-out`: things the user opens.
pub fn fast(t: &Tokens) -> Curve {
    tween(t.numbers.duration_fast, t.easings.ease_out)
}
