//! The Glass look: which surfaces let what is behind them through, and what they paint instead.
//!
//! Glass is a layer over a dark theme, not a theme: `colors.background` stays opaque, and only
//! the surfaces that ask here turn translucent. The app calls [`sync`] once per build, before it
//! draws anything; a flag rather than a parameter, as [`crate::pointer`] does it, because every
//! menu and card would otherwise carry it.

use std::cell::Cell;

use rune::{BackdropBlur, Color, El};
use theme::Tokens;

/// The window tint's range and default, in percent.
pub const OPACITY_MIN: f64 = 15.0;
pub const OPACITY_MAX: f64 = 100.0;
pub const OPACITY_DEFAULT: f64 = 85.0;

/// The inset workspace card's corner, and its gap to the window's edges.
pub const CARD_RADIUS: f32 = 10.0;
pub const CARD_GAP: f32 = 6.0;

/// The blur behind a floating surface, in points.
const BLUR: f32 = 24.0;
/// Colour the blur would wash out, put back.
const SATURATION: f32 = 1.5;
/// How far the blur is dimmed: white behind a menu (an image, a web page) shows as this grey.
const BRIGHTEST: f32 = 0.55;
/// How much of its own colour a floating surface keeps at least.
const FLOAT_ALPHA: f32 = 0.6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glass {
    /// Surfaces are glass.
    pub on: bool,
    /// The system draws the blurred desktop behind this window. Without it the window's own
    /// ground stays solid, and only what floats inside the window is glass.
    pub desktop: bool,
    /// The window tint's opacity, 0 to 1.
    pub opacity: f32,
}

thread_local! {
    static LOOK: Cell<Glass> = const { Cell::new(Glass { on: false, desktop: false, opacity: 1.0 }) };
}

pub fn sync(look: Glass) {
    LOOK.with(|l| l.set(look));
}

pub fn look() -> Glass {
    LOOK.with(Cell::get)
}

pub fn on() -> bool {
    look().on
}

/// The tint over the whole window: the theme's ground, translucent over the desktop.
pub fn window(t: &Tokens) -> Color {
    let look = look();
    if look.on && look.desktop { t.colors.background.alpha(look.opacity) } else { t.colors.background }
}

/// The wash that lifts the rail, the tool strip and the gaps round the card off the card.
pub fn wash(t: &Tokens) -> Color {
    t.colors.foreground.alpha(0.05)
}

/// The inset card's own fill: a shade deeper than the washed window round it.
pub fn card(t: &Tokens) -> Color {
    t.colors.background.mix(Color::BLACK, 0.5).alpha(0.4)
}

/// A hairline on glass, `solid` otherwise.
pub fn line(t: &Tokens, solid: Color) -> Color {
    if on() { t.colors.foreground.alpha(0.1) } else { solid }
}

/// The ground of a pane inside the card, which shows the card; `solid` without glass.
pub fn pane(solid: Color) -> Color {
    if on() { Color::TRANSPARENT } else { solid }
}

/// An inset in a pane (a code block, a table): a faint wash on glass, `solid` without it.
pub fn well(t: &Tokens, solid: Color) -> Color {
    if on() { t.colors.foreground.alpha(0.04) } else { solid }
}

/// The least of `fill` that keeps the theme's text at 4.5:1 with white behind the glass, so a
/// menu reads over anything.
pub fn float_alpha(t: &Tokens, fill: Color) -> f32 {
    let encode = rune::color::extended_srgb_encode;
    let decode = rune::color::extended_srgb_decode;
    let mut alpha = FLOAT_ALPHA;
    while alpha < 0.95 {
        // Rune blends in sRGB, as CSS does.
        let over_white = |c: f32| decode(encode(c) * alpha + BRIGHTEST * (1.0 - alpha));
        let worst = Color { r: over_white(fill.r), g: over_white(fill.g), b: over_white(fill.b), a: 1.0 };
        if crate::paint::contrast(t.colors.popover_foreground, worst) >= 4.5 {
            break;
        }
        alpha += 0.05;
    }
    alpha.min(0.95)
}

pub trait Float {
    /// The ground of a surface that floats over the workspace: frosted glass, or `solid`.
    fn float_fill(self, t: &Tokens, solid: Color) -> El;
}

impl Float for El {
    fn float_fill(self, t: &Tokens, solid: Color) -> El {
        if !on() {
            return self.fill(solid);
        }
        self.backdrop_blur(BackdropBlur::new(BLUR).saturate(SATURATION).brightness(BRIGHTEST)).fill(solid.alpha(float_alpha(t, solid)))
    }
}

#[cfg(test)]
#[path = "glass_tests.rs"]
mod tests;
