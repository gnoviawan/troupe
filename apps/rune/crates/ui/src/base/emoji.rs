//! Emoji that stand alone in a box of their own, such as the signs of who reads a message: whether
//! this computer draws them, and one box whose emoji changes softly now and then.

use rune::{Cycle, El, el, row, text};
use theme::Tokens;

use crate::type_::sans;

/// The colour fonts that systems bring or people install. Any other one that Rune would take for
/// emoji is not known here, and then the caller's words stay.
#[cfg(not(target_arch = "wasm32"))]
const FONTS: &[&str] = &[
    "Noto Color Emoji",
    "Apple Color Emoji",
    "Segoe UI Emoji",
    "Twitter Color Emoji",
    "Twemoji",
    "JoyPixels",
    "OpenMoji",
    "Blobmoji",
];

/// Whether this computer draws every one of `signs`, and not an empty box. It reads a font, so ask
/// once and keep the answer.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn can_draw(signs: &[&str]) -> bool {
    let letters: Vec<char> = signs.iter().flat_map(|sign| sign.chars()).collect();
    FONTS.iter().any(|font| rune::text::family_coverage(font, &letters) == Some(letters.len()))
}

/// In a browser the page cannot read the fonts, and Rune has the browser draw what its own fonts lack.
/// So each sign is drawn there on a small canvas in black: an emoji brings its own colours, and an empty
/// box stays black.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn can_draw(signs: &[&str]) -> bool {
    use wasm_bindgen::JsCast;

    /// The side of the square for one sign, in pixels, and how light a pixel is that is not black.
    const SIDE: usize = 24;
    const LIT: u8 = 48;
    let pixels = || {
        let canvas = web_sys::window()?.document()?.create_element("canvas").ok()?;
        let canvas: web_sys::HtmlCanvasElement = canvas.dyn_into().ok()?;
        canvas.set_width(u32::try_from(SIDE * signs.len()).ok()?);
        canvas.set_height(SIDE as u32);
        let on: web_sys::CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
        on.set_font("16px system-ui, sans-serif");
        for (nth, sign) in signs.iter().enumerate() {
            on.fill_text(sign, (nth * SIDE) as f64, 18.0).ok()?;
        }
        Some(on.get_image_data(0.0, 0.0, (SIDE * signs.len()) as f64, SIDE as f64).ok()?.data().0)
    };
    let Some(pixels) = pixels() else { return false };
    let mut lit = vec![false; signs.len()];
    for (at, pixel) in pixels.chunks_exact(4).enumerate() {
        if pixel[3] > LIT && pixel[..3].iter().any(|part| *part > LIT) {
            lit[at % (SIDE * signs.len()) / SIDE] = true;
        }
    }
    lit.into_iter().all(|is_lit| is_lit)
}

/// The side of the box: the widest emoji font has room in it at [`SIZE`].
pub const BOX: f32 = 20.0;
const SIZE: f32 = 15.0;
/// An emoji stands on the line of the text, which puts it lower than the middle of its box by this.
const LOW: f32 = 1.0;
/// How many signs take turns in one box, for how long each, and how long one takes to go or to come.
const TURNS: usize = 3;
const STAYS_S: f32 = 2.4;
const FADE: f32 = 0.2 / (STAYS_S * TURNS as f32);
/// How much later the next box changes, as a part of a whole round, and how many do not change with
/// another one.
const LATER: f32 = 0.034;
const APART: usize = 8;
/// Nobody sees it, and a loop that never goes to nothing is drawn without the rest of the window.
const GONE: f32 = 0.002;
/// Steps a second of a change. Between two changes nothing is drawn.
const FPS: f32 = 20.0;
const THIRD: f32 = 1.0 / TURNS as f32;
/// One sign is there for the first third of a round. The one before it is gone when it comes.
const SHOWS: &[(f32, f32)] = &[
    (0.0, 1.0),
    (THIRD - 2.0 * FADE, 1.0),
    (THIRD - FADE, GONE),
    (1.0 - FADE, GONE),
    (1.0, 1.0),
];

/// One of `signs` in a box that is always as large, whatever is in it. Three of them take turns, and
/// the boxes `nth` and `nth + 1` do not change at the same moment. With fewer, or where motion is
/// reduced, the first one stays. Decorative: what it says has to stand somewhere in words.
#[must_use]
pub fn changing(t: &Tokens, signs: &[&'static str], nth: usize) -> El {
    let drawn = |sign: &'static str| text(sign).font(sans(SIZE, 400.0, BOX)).color(t.colors.foreground).single_line().shrink_by(0.0).a11y_hidden();
    let over = |sign: El| row().absolute(0.0, -LOW).size(BOX, BOX).center().a11y_hidden().child(sign);
    let place = el().size(BOX, BOX).shrink_by(0.0).a11y_hidden();
    if signs.len() < TURNS || crate::motion::reduced_motion() {
        // A key of its own, so that it is no sign that took turns before.
        return place.children(signs.first().map(|first| over(drawn(*first)).key("still")));
    }
    let after = (nth % APART) as f32 * LATER;
    let turns = signs.iter().take(TURNS).enumerate();
    // The loop is on the text itself: on a box with something in it the whole window is drawn for it.
    place.children(turns.map(|(turn, sign)| {
        let phase = turn as f32 * THIRD - after;
        over(drawn(*sign).cycle(Cycle { period: STAYS_S * TURNS as f32, phase, stops: SHOWS, still: GONE, fps: FPS }))
    }))
}

#[cfg(test)]
#[path = "emoji_tests.rs"]
mod tests;
