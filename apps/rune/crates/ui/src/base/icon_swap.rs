//! `IconSwap` (`components/ui/icon-swap.tsx`): a 14 px slot that cross-fades between glyphs
//! keyed by state, scaling from .96. Reduced motion replaces the glyph at once.

use rune::{El, Icon, Transition, icon, row};

/// The glyph for the current state, in a square slot of `size`. `key` changes with the state,
/// so Rune's presence runs the old glyph's exit and the new one's entrance.
pub fn icon_swap(glyph: &'static Icon, key: &str, size: f32, ink: rune::Color) -> El {
    icon_swap_hover(glyph, key, size, ink, None)
}

/// `icon_swap` whose resting glyph brightens to `hover` inside its hover group, as a bare icon
/// in an `IconActionButton` does.
pub fn icon_swap_hover(glyph: &'static Icon, key: &str, size: f32, ink: rune::Color, hover: Option<rune::Color>) -> El {
    // Under reduced motion the new glyph replaces the old one at once: no scale, no fade.
    let swap = if crate::base::shimmer_text::reduced_motion() { Transition::none() } else { Transition::scale(0.96) };
    let mut glyph = icon(glyph, size).color(ink).key(format!("icon-swap/{key}")).transition(swap);
    if let Some(hover) = hover {
        glyph = glyph.group_color(hover);
    }
    row().w(size).h(size).center().child(glyph)
}
