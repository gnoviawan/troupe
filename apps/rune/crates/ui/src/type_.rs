//! The web client's type ramp as Rune text styles. Sizes and line heights are the computed
//! values Chromium reports (Tailwind's `text-*` with `leading-*`); every sans style carries
//! [`theme::INTER_FEATURES`].

use rune::TextStyle;

/// Inter at `size`/`line_height` and `weight`, with Troupe's Inter features.
pub const fn sans(size: f32, weight: f32, line_height: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .lh(line_height)
        .features(theme::INTER_FEATURES)
}

/// Paper Mono at `size`/`line_height`.
pub const fn mono(size: f32, weight: f32, line_height: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(line_height).mono()
}

/// `text-2xs`, `text-3xs` and `text-4xs`: `--font-size-micro`, 12 px on a desktop pointer. They
/// set no line height, so they inherit the root's 1.5.
pub const MICRO: f32 = 12.0;
/// `text-xs` (12/16).
pub const XS: f32 = 12.0;
/// `text-sm` (14/20).
pub const SM: f32 = 14.0;
/// `text-base` (16/24).
pub const BASE: f32 = 16.0;

pub const TEXT_XS: TextStyle = sans(XS, 400.0, 16.0);
pub const TEXT_SM: TextStyle = sans(SM, 400.0, 20.0);
pub const TEXT_BASE: TextStyle = sans(BASE, 400.0, 24.0);
pub const MONO_XS: TextStyle = mono(XS, 400.0, 16.0);

/// 12/16 at 500: menu and row labels that carry weight, chips, kbd keys.
pub const TEXT_XS_MEDIUM: TextStyle = sans(XS, 500.0, 16.0);
/// `.label-section` (12 px, 500, 1.4): section labels over lists and panels.
pub const LABEL_SECTION: TextStyle = sans(XS, 500.0, 16.8);
/// 14/20 at 500: button labels and field values that lead a row.
pub const TEXT_SM_MEDIUM: TextStyle = sans(SM, 500.0, 20.0);
/// 15/24: the phone floor (`docs/design/typography.md`): what 12 and 14 px text becomes on a
/// coarse pointer.
pub const TEXT_TOUCH: TextStyle = sans(15.0, 400.0, 24.0);
/// 15/24 at 500: a phone row's leading label.
pub const TEXT_TOUCH_MEDIUM: TextStyle = sans(15.0, 500.0, 24.0);
/// 15/24 at 600: a phone section heading.
pub const TEXT_TOUCH_SEMIBOLD: TextStyle = sans(15.0, 600.0, 24.0);
/// Paper Mono 15/24: mono text on the phone floor.
pub const MONO_TOUCH: TextStyle = mono(15.0, 400.0, 24.0);
/// `font` on this pointer: under a finger, text smaller than the phone floor is 15/24.
pub fn floored(mut font: TextStyle) -> TextStyle {
    if crate::pointer::coarse() && font.size < TEXT_TOUCH.size {
        font.size = TEXT_TOUCH.size;
        font.line_height = TEXT_TOUCH.line_height;
    }
    font
}
/// 20/28 (`text-xl`) at 600: a card's large title or value.
pub const TITLE_XL: TextStyle = sans(20.0, 600.0, 28.0);
/// 24/32 (`text-2xl`) at 600: a card's main number.
pub const TITLE_2XL: TextStyle = sans(24.0, 600.0, 32.0);
/// 30/36 (`text-3xl`) at 600: the one number a card is about.
pub const TITLE_3XL: TextStyle = sans(30.0, 600.0, 36.0);
/// 16/24 at 600: dialog, sheet and card titles.
pub const TITLE: TextStyle = sans(BASE, 600.0, 24.0);
/// 18/28 at 600: the largest overlay title (shortcuts, onboarding).
pub const TITLE_LG: TextStyle = sans(18.0, 600.0, 28.0);
/// Paper Mono 18/28 at 600: a one-time code the reader types on another device.
pub const MONO_CODE: TextStyle = mono(18.0, 600.0, 28.0);
/// 12/16 at 600: a dense row's emphasised name or count.
pub const TEXT_XS_SEMIBOLD: TextStyle = sans(XS, 600.0, 16.0);
/// 14/20 at 600: small headings inside cards and panels.
pub const TEXT_SM_SEMIBOLD: TextStyle = sans(SM, 600.0, 20.0);
/// 16/24 at 500.
pub const TEXT_BASE_MEDIUM: TextStyle = sans(BASE, 500.0, 24.0);
/// 12/19.5 (`leading-relaxed`): prose read at 12 px, as tool output and notes.
pub const TEXT_XS_RELAXED: TextStyle = sans(XS, 400.0, 19.5);
/// Paper Mono 12/16 at 500: mono chips and labels that lead.
pub const MONO_XS_MEDIUM: TextStyle = mono(XS, 500.0, 16.0);
/// Paper Mono 12/19.5 (`leading-relaxed`): code read as prose.
pub const MONO_XS_RELAXED: TextStyle = mono(XS, 400.0, 19.5);
/// Paper Mono 14/20 (`font-mono text-sm`).
pub const MONO_SM: TextStyle = mono(SM, 400.0, 20.0);

#[cfg(test)]
#[path = "type_tests.rs"]
mod tests;
