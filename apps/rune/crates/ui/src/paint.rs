//! Paint helpers the components share.

use rune::{Color, El, Shadow, el};
use theme::Tokens;

/// Adds a CSS `box-shadow` list. CSS paints the first layer on top; Rune paints each added
/// layer above the ones before it, so the list goes on in reverse.
pub fn shadows(e: El, list: &[Shadow]) -> El {
    list.iter().rev().fold(e, |e, s| e.box_shadow(*s))
}

/// `card` round its `content`, cut to the card's corners. A clip also cuts what the clipped element
/// draws outside its box, so it goes on a layer inside the card: the card keeps its ring and shadow.
pub fn clipped(card: El, radius: f32, content: El) -> El {
    card.radius(radius).child(content.w_full().clip_rounded(radius))
}

/// The line round a picture, drawn over it: it keeps one apart from its ground whatever its
/// colours. A child of what holds the picture.
pub fn hairline(t: &Tokens, radius: f32) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(radius).border(1.0, t.colors.foreground.alpha(0.1))
}

/// WCAG contrast of two opaque colours.
pub fn contrast(a: Color, b: Color) -> f32 {
    let (la, lb) = (a.luminance() + 0.05, b.luminance() + 0.05);
    la.max(lb) / la.min(lb)
}

/// `base` as text on `ground`: it keeps its hue and moves in lightness until it reads at 4.5:1.
pub fn readable(base: Color, ground: Color) -> Color {
    let toward = if ground.luminance() < 0.18 { 1.0 } else { 0.0 };
    let [l, a, b, _] = base.to_oklab();
    let mut ink = base;
    for step in 0..=20 {
        if contrast(ink, ground) >= 4.5 {
            break;
        }
        let k = step as f32 / 20.0;
        ink = Color::from_oklab([l + (toward - l) * k, a * (1.0 - k), b * (1.0 - k), 1.0]);
    }
    ink
}

/// A full pill radius (`rounded-full`).
pub const PILL: f32 = 9999.0;

/// CSS-order padding: top, right, bottom, left.
pub fn pad(e: El, [top, right, bottom, left]: [f32; 4]) -> El {
    e.pt(top).pr(right).pb(bottom).pl(left)
}
