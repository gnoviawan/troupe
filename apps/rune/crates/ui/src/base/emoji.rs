//! Emoji that stand alone, such as a reaction on a message: whether this computer draws them.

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
    // What joins two emoji into one, and what asks for the colours, is a letter of no font.
    let joins = |letter: &char| matches!(letter, '\u{200d}' | '\u{fe0f}');
    let letters: Vec<char> = signs.iter().flat_map(|sign| sign.chars()).filter(|letter| !joins(letter)).collect();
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
