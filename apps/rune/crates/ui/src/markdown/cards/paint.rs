//! The colours, lengths and corner radii a program writes, checked before use: one of the
//! library's colour names, drawn in the theme's own colour for it, or a CSS colour.

use std::str::FromStr;

use openui_lang::{Element, Value};
use rune::{Color, El};
use theme::Tokens;

use super::draw::{string, tone};
use crate::settings::tone_look;

/// The colours of a chart's series and slices, in the order that keeps neighbours furthest apart
/// for colour-blind readers.
pub(super) fn series(t: &Tokens) -> [Color; 6] {
    let c = &t.colors;
    [c.project_blue, c.project_orange, c.project_purple, c.project_green, c.project_pink, c.project_cyan]
}

/// A CSS colour: hex, `rgb()`, `hsl()` or a name.
fn css(name: &str) -> Option<Color> {
    let c = svgtypes::Color::from_str(name.trim()).ok()?;
    Some(Color::srgba_u8(c.red, c.green, c.blue, c.alpha))
}

/// `name` as text, a glyph or a stroke.
pub(super) fn ink(t: &Tokens, name: &str) -> Option<Color> {
    let c = &t.colors;
    Some(match name {
        "ink" | "surface" => c.foreground,
        "muted" | "faint" => c.muted_foreground,
        "canvas" => c.card,
        "border" => c.border,
        // Blue as a name for something: `primary` is for live work and the one filled button.
        "info" => c.project_blue,
        "success" | "warning" | "danger" => tone_look(t, tone(name)).1,
        "purple" => c.project_purple,
        "pink" => c.project_pink,
        // The same as a chart's own, so a legend beside one can name them.
        "chart1" | "chart2" | "chart3" | "chart4" | "chart5" | "chart6" => series(t)[usize::from(name.as_bytes()[5] - b'1')],
        name => return css(name),
    })
}

/// `name` behind content, and the text colour that reads on it where the theme's own does not.
pub(super) fn ground(t: &Tokens, name: &str) -> Option<(Color, Option<Color>)> {
    let c = &t.colors;
    Some(match name {
        "canvas" => (c.card, None),
        "surface" => (c.muted.alpha(0.4), None),
        "surface-strong" => (c.muted, None),
        "border" => (c.border, None),
        "info" | "success" | "warning" | "danger" | "purple" | "pink" => (ink(t, name)?.alpha(0.1), None),
        name => {
            let fill = ink(t, name)?;
            // See-through enough that the page decides.
            (fill, (fill.a > 0.5).then(|| legible(fill)))
        }
    })
}

/// `name` inside a drawn shape: "surface" is a tint there, as behind anything else, since a label
/// may lie on it. As the colour of the label itself it is text.
pub(super) fn filling(t: &Tokens, name: &str) -> Option<Color> {
    match name {
        "surface" | "surface-strong" => ground(t, name).map(|(tint, _)| tint),
        name => ink(t, name),
    }
}

/// Black or white, whichever has the greater contrast on `fill`.
pub(super) fn legible(fill: Color) -> Color {
    let l = fill.luminance();
    if (l + 0.05) / 0.05 > 1.05 / (l + 0.05) { Color::BLACK } else { Color::WHITE }
}

/// A corner radius: a size's name, or px.
pub(super) fn radius(e: &Element) -> Option<f32> {
    match e.props.get("radius") {
        Some(Value::Num(n)) if n.is_finite() => Some(n.clamp(0.0, 999.0) as f32),
        Some(Value::Str(name)) => Some(match name.as_str() {
            "sm" => 6.0,
            "md" => 10.0,
            "lg" => 12.0,
            "xl" => 14.0,
            "full" => 999.0,
            _ => return None,
        }),
        _ => None,
    }
}

/// A width or height: px, or a share of the room there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Length {
    Px(f32),
    Share(f32),
}

/// The longest side a program gives a box, in px.
const MAX_SIDE: f32 = 2000.0;

pub(super) fn length(e: &Element, prop: &str) -> Option<Length> {
    let px = |n: f32| n.is_finite().then(|| Length::Px(n.clamp(0.0, MAX_SIDE)));
    if let Some(Value::Num(n)) = e.props.get(prop) {
        return px(*n as f32);
    }
    let written = string(e, prop);
    let split = written.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(written.len());
    let (n, unit) = (written[..split].parse::<f32>().ok()?, written[split..].trim());
    match unit {
        "" | "px" => px(n),
        "em" | "rem" => px(n * 16.0),
        "%" => Some(Length::Share((n / 100.0).clamp(0.0, 1.0))),
        _ => None,
    }
}

pub(super) fn wide(e: El, width: Option<Length>) -> El {
    match width {
        Some(Length::Px(n)) => e.w(n).max_w_full(),
        Some(Length::Share(n)) => e.w_frac(n),
        None => e,
    }
}

pub(super) fn tall(e: El, height: Option<Length>) -> El {
    match height {
        Some(Length::Px(n)) => e.h(n),
        // A share of a height that follows its content is that content's height.
        _ => e,
    }
}
