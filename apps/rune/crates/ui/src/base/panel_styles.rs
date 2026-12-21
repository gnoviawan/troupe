//! Panel chrome from `components/ui/panel-styles.ts`: the segmented track, the pressed pill, the
//! panel field, the 40 px panel header and the quiet icon buttons. As on the web, these hold only
//! the look; heights and widths stay at the call site unless the constant fixes them.

use rune::{El, Icon, TextEdit, icon, row, text, text_input};
use theme::Tokens;

use crate::paint::shadows;
use crate::type_::sans;

/// A segmented track: a bordered `card` strip whose active segment is a keycap.
pub struct Segmented<'a> {
    label: String,
    items: &'a [&'a str],
    active: usize,
}

impl<'a> Segmented<'a> {
    pub fn new(label: impl Into<String>, items: &'a [&'a str], active: usize) -> Segmented<'a> {
        Segmented {
            label: label.into(),
            items,
            active,
        }
    }

    /// The track; segment `i` is keyed `"{key}/{i}"`, and pressing it calls `on_pick(state, i)`.
    pub fn build<S: 'static>(
        self,
        t: &Tokens,
        key: &str,
        capitalize: bool,
        on_pick: impl Fn(&mut S, usize) + Clone + 'static,
    ) -> El {
        let c = &t.colors;
        let mut track = row()
            .role("tablist")
            .label(self.label)
            .gap(2.0)
            .padding(3.0)
            .radius(8.0)
            .fill(c.card)
            .border(1.0, c.border);
        for (i, item) in self.items.iter().enumerate() {
            let active = i == self.active;
            let name = if capitalize { capitalized(item) } else { (*item).to_owned() };
            let mut seg = row()
                .key(Self::segment_key(key, i))
                .role("tab")
                .label(name.clone())
                .checked(active)
                .h(28.0)
                .px(8.0)
                .center()
                .radius(6.0)
                .focusable(true)
                .focus_ring(2.0, 0.0, c.focus_ring)
                .child(
                    text(name)
                        .font(sans(12.0, 500.0, 16.0))
                        .color(if active { c.foreground } else { c.muted_foreground }),
                );
            let pick = on_pick.clone();
            seg = seg.on_press(move |s: &mut S| pick(s, i));
            if active {
                seg = shadows(seg.fill(c.keycap_fill), &t.shadows.keycap_shadow);
            }
            track = track.child(seg);
        }
        track
    }

    pub fn segment_key(key: &str, i: usize) -> String {
        format!("{key}/{i}")
    }
}

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A bordered on/off pill (option pills, multi-select answers): a foreground wash when pressed.
pub fn pressed_toggle(t: &Tokens, label: impl Into<String>, pressed: bool) -> El {
    let c = &t.colors;
    let label = label.into();
    let mut e = row()
        .role("button")
        .checked(pressed)
        .label(label.clone())
        .h(28.0)
        .px(11.0)
        .center()
        .radius(6.0)
        .border(1.0, c.border)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            text(label)
                .font(sans(12.0, 400.0, 16.0))
                .color(if pressed { c.foreground } else { c.muted_foreground }),
        );
    e = if pressed {
        e.fill(c.foreground.alpha(0.1))
    } else {
        e.hover(c.foreground.alpha(0.03))
    };
    e
}

/// `BAND_FOCUS_CLASS` (`focus-within:border-focus-ring`): a search band `h` px tall whose bottom
/// hairline turns `focus-ring` while focus is anywhere inside it (the palette's field), and is
/// `border` otherwise. `content` lays out in a row with `px` either side, items centred, 8 apart.
///
/// Rune can't recolour one border side on focus, so the band draws a 1 px `focus_within_ring`
/// just inside its own box, over its hairline, and runs 1 px past the clip on its top, left and
/// right: only the ring's bottom edge shows.
pub fn focus_band(t: &Tokens, key: &str, h: f32, px: f32, content: Vec<El>) -> El {
    let c = &t.colors;
    let band = rune::row()
        .key(key.to_owned())
        .pin(Some(-1.0), Some(-1.0), Some(-1.0), Some(0.0))
        .pl(px + 1.0)
        .pr(px + 1.0)
        .pt(1.0)
        .pb(1.0)
        .items_center()
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
        .children(content);
    rune::el().key(format!("{key}-clip")).w_full().h(h).clip_rounded(0.0).child(band)
}

/// The panel text field: the field surface at 12 px (16 px on a coarse pointer), 32 px tall
/// (44 px on a coarse pointer) with its line centred.
///
/// The line is centred by `align_y(Align::Center)`, as a web `<input>` centres it, not by
/// padding, so a caller that gives the field another height (`panel_field(..).h(28.0)`) keeps
/// it centred too.
pub fn panel_field(t: &Tokens, edit: &TextEdit, placeholder: &str, coarse: bool) -> El {
    panel_field_h(t, edit, placeholder, coarse, if coarse { 44.0 } else { 32.0 })
}

/// [`panel_field`] `h` px tall, its line centred at that height.
pub fn panel_field_h(t: &Tokens, edit: &TextEdit, placeholder: &str, coarse: bool, h: f32) -> El {
    let c = &t.colors;
    let font = if coarse { sans(16.0, 400.0, 24.0) } else { sans(12.0, 400.0, 16.0) };
    text_input(edit, font)
        .single_line()
        .align_y(rune::Align::Center)
        .h(h)
        .label(placeholder.to_owned())
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .px(11.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border.alpha(0.6))
        .focus_within_ring(1.0, -1.0, c.focus_ring)
}

/// A quiet icon button: a muted glyph and a faint foreground wash on hover, a deeper one while
/// pressed (the two add up to [`QUIET_PRESS`] over the surface). Size stays at the call site
/// ([`panel_icon_button`] is the 28 px one).
pub fn quiet_icon_button(t: &Tokens, glyph: &'static Icon, label: impl Into<String>, side: f32, glyph_size: f32) -> El {
    quiet_icon_button_inked(t, glyph, label, side, glyph_size, t.colors.muted_foreground)
}

/// The foreground wash a pressed quiet icon button shows (hover's 3 % plus the press on top).
pub const QUIET_PRESS: f32 = 0.08;

/// [`quiet_icon_button`] with its glyph inked `ink` at rest; the hover group still brightens it.
fn quiet_icon_button_inked(t: &Tokens, glyph: &'static Icon, label: impl Into<String>, side: f32, glyph_size: f32, ink: rune::Color) -> El {
    let c = &t.colors;
    row()
        .role("button")
        .label(label)
        .w(side)
        .h(side)
        .center()
        .radius(6.0)
        .hover(c.foreground.alpha(0.03))
        .press(c.foreground.alpha(QUIET_PRESS - 0.03))
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(icon(glyph, glyph_size).color(ink).group_color(c.foreground))
}

/// The 28 px panel-header icon button with a 14 px glyph.
pub fn panel_icon_button(t: &Tokens, glyph: &'static Icon, label: impl Into<String>) -> El {
    quiet_icon_button(t, glyph, label, 28.0, 14.0)
}

/// [`panel_icon_button`] as a toggle: while `on`, the glyph reads `foreground` like React's
/// `text-foreground` on a pressed panel button; the button itself keeps the quiet look (no fill).
pub fn panel_icon_toggle(t: &Tokens, glyph: &'static Icon, label: impl Into<String>, on: bool) -> El {
    let ink = if on { t.colors.foreground } else { t.colors.muted_foreground };
    quiet_icon_button_inked(t, glyph, label, 28.0, 14.0, ink)
}

/// The 40 px panel header: a `.label-section` title at the start, `actions` at the end.
pub fn panel_header(t: &Tokens, title: impl Into<String>, actions: Vec<El>) -> El {
    row()
        .h(40.0)
        .items_center()
        .justify_between()
        .pl(16.0)
        .pr(6.0)
        .child(
            text(title.into())
                .font(sans(12.0, 500.0, 16.8))
                .color(t.colors.foreground)
                .role("heading"),
        )
        .child(row().children(actions))
}

#[cfg(test)]
#[path = "panel_styles_tests.rs"]
mod tests;
