//! Panel chrome from `components/ui/panel-styles.ts`: the segmented track, the pressed pill, the
//! panel field, the 40 px panel header and the quiet icon buttons. As on the web, these hold only
//! the look; heights and widths stay at the call site unless the constant fixes them.

use std::rc::Rc;

use rune::{El, Icon, Key, KeyEvent, TextEdit, Tx, el, icon, row, text, text_input};
use theme::Tokens;

use crate::paint::shadows;
use crate::pointer::{TOUCH_TARGET, coarse};
use crate::type_::{LABEL_SECTION, TEXT_BASE, TEXT_XS, TEXT_XS_MEDIUM};

/// The hit height a quiet icon button reaches on a fine pointer: a mouse lands 4 px above or
/// below a 28 px button. (The width stays the button's: see [`quiet_icon_button_press`].)
pub const QUIET_HIT: f32 = 36.0;

/// A segment's drawn height (`h-7`).
pub const SEGMENT_H: f32 = 28.0;
/// The track's inset round its segments (`p-0.5` inside the 1 px border).
const TRACK_INSET: f32 = 3.0;

/// `e` (drawn `w`×`h`) reaching `min_w`×`min_h` for the pointer, centred on it, with its look,
/// layout footprint and focus unchanged, as React's `after:-inset-*` pseudo-element reaches past
/// a control. Rune has no hit slop and a press on an element without a handler of its own
/// doesn't reach its parent's, so the reach is up to four invisible strips pinned round `e`'s
/// edges (never over it, so a press on `e` itself still shows its press overlay), each given
/// the same handler by `handle`. Pass `0.0` for an axis to leave alone.
pub(crate) fn reach_with(e: El, w: f32, h: f32, min_w: f32, min_h: f32, handle: impl Fn(El) -> El) -> El {
    let (dx, dy) = (((min_w - w) / 2.0).max(0.0), ((min_h - h) / 2.0).max(0.0));
    let strip = |s: El| handle(s.a11y_hidden());
    let mut e = e;
    if dy > 0.0 {
        e = e
            .child(strip(el().pin(Some(-dx), Some(-dy), Some(-dx), None).h(dy)))
            .child(strip(el().pin(Some(-dx), None, Some(-dx), Some(-dy)).h(dy)));
    }
    if dx > 0.0 {
        e = e
            .child(strip(el().pin(Some(-dx), Some(0.0), None, Some(0.0)).w(dx)))
            .child(strip(el().pin(None, Some(0.0), Some(-dx), Some(0.0)).w(dx)));
    }
    e
}

/// [`reach_with`] whose strips press with `on_press`, which `e` also gets.
pub(crate) fn reach_press<S: 'static>(
    e: El,
    w: f32,
    h: f32,
    min_w: f32,
    min_h: f32,
    on_press: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    let strip_press = on_press.clone();
    reach_with(e, w, h, min_w, min_h, move |s| {
        let f = strip_press.clone();
        s.on_press(move |st: &mut S, tx: &mut Tx| f(st, tx))
    })
    .on_press(move |st: &mut S, tx: &mut Tx| on_press(st, tx))
}

/// A segmented track: a bordered `card` strip whose active segment is a keycap.
pub struct Segmented<'a> {
    label: String,
    items: &'a [&'a str],
    active: usize,
    icons: Option<&'a [&'static Icon]>,
    counts: Option<&'a [Option<String>]>,
    options: Option<&'a [bool]>,
    helps: Option<&'a [Option<&'a str>]>,
    touch: Option<rune::TextStyle>,
}

impl<'a> Segmented<'a> {
    pub fn new(label: impl Into<String>, items: &'a [&'a str], active: usize) -> Segmented<'a> {
        Segmented {
            label: label.into(),
            items,
            active,
            icons: None,
            counts: None,
            options: None,
            helps: None,
            touch: None,
        }
    }

    /// A page's own switch, as Crew's pages draw it: a `muted` strip with no border and 24 px
    /// segments. `counts[i]`, when there is one, is drawn after item `i`; an empty slice
    /// draws none.
    pub fn page(mut self, counts: &'a [Option<String>]) -> Self {
        self.counts = Some(counts);
        self
    }

    /// A setting's values rather than views: a `radiogroup` as wide as its parent with equal
    /// segments. `enabled[i]` is whether segment `i` can be picked. Left, Right, Home and End
    /// move focus between the segments that can; Return and Space pick. An `active` past the
    /// last segment draws none as chosen.
    pub fn options(mut self, enabled: &'a [bool]) -> Self {
        self.options = Some(enabled);
        self
    }

    /// What segment `i` says under the pointer: what a pick means, or why it can't be picked. A
    /// reader hears the reason with the segment's name.
    pub fn helps(mut self, helps: &'a [Option<&'a str>]) -> Self {
        self.helps = Some(helps);
        self
    }

    /// Icon segments: segment `i` draws `icons[i]` (14 px) and keeps `items[i]` as its
    /// accessible name and tooltip, for a set of glyphs (viewport presets, layouts).
    pub fn icons(mut self, icons: &'a [&'static Icon]) -> Self {
        self.icons = Some(icons);
        self
    }

    /// A track as tall as a finger needs, its names in `font`.
    pub fn touch(mut self, font: rune::TextStyle) -> Self {
        self.touch = Some(font);
        self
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
        // React's `p-0.5` sits inside a 1 px border, so a segment starts 3 px in from the track's
        // outer edge. A Rune border is drawn inside the padding box and takes no layout space, so
        // the 1 px border joins the padding here: 3, not 2. A page's track has no border: 2.
        let page = self.counts.is_some();
        let (seg_h, seg_px, inset) = if page { (24.0, 10.0, 2.0) } else { (SEGMENT_H, 8.0, TRACK_INSET) };
        let (seg_h, font) = self.touch.map_or((seg_h, TEXT_XS_MEDIUM), |font| (TOUCH_TARGET - 2.0 * inset, font));
        let mut track = row()
            .role(if self.options.is_some() { "radiogroup" } else { "tablist" })
            .label(self.label)
            .gap(2.0)
            .padding(inset)
            .radius(8.0);
        track = if page { track.fill(c.muted) } else { track.fill(c.card).border(1.0, c.border) };
        if self.options.is_some() {
            track = track.w_full();
        }
        let stops: Rc<[usize]> = self.options.unwrap_or_default().iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i).collect();
        for (i, item) in self.items.iter().enumerate() {
            let enabled = self.options.is_none_or(|on| on.get(i).copied().unwrap_or(false));
            let active = i == self.active;
            let name = if capitalize { capitalized(item) } else { (*item).to_owned() };
            let count = self.counts.and_then(|counts| counts.get(i)).and_then(Option::as_deref);
            let mut seg = row()
                .key(Self::segment_key(key, i))
                .role(if self.options.is_some() { "radio" } else { "tab" })
                .label(count.map_or_else(|| name.clone(), |n| format!("{name} {n}")))
                .checked(active)
                .h(seg_h)
                .px(seg_px)
                .gap(6.0)
                .center()
                .radius(6.0)
                .focusable(enabled)
                .disabled(!enabled)
                // Inset: segments sit 2 px apart, so an outset ring would cover the neighbour.
                .focus_ring(2.0, -2.0, c.focus_ring);
            if let Some(help) = self.helps.and_then(|h| h.get(i).copied().flatten()) {
                seg = seg.help(help.to_owned());
                if !enabled {
                    seg = seg.label(format!("{name} \u{2014} {help}"));
                }
            }
            let ink = if active { c.foreground } else { c.muted_foreground };
            let glyph = self.icons.and_then(|icons| icons.get(i).copied());
            if glyph.is_some() {
                seg = seg.help(name.clone());
            }
            let mut label = match glyph {
                Some(g) => icon(g, 14.0).color(ink),
                None => text(name).font(font).color(ink).single_line(),
            };
            if self.options.is_some() {
                seg = seg.grow(1.0).flex_basis(0.0).min_w(0.0).px(4.0);
                label = label.truncate().min_w(0.0);
            }
            if !enabled {
                seg = seg.opacity(0.5);
            } else if !active {
                // `hover:text-foreground active:bg-foreground/[0.06]`.
                label = label.group_color(c.foreground);
                seg = seg.hover_group_pointer().press(c.foreground.alpha(0.06));
            }
            seg = seg.child(label);
            if let Some(n) = count {
                seg = seg.child(text(n.to_owned()).font(font).color(c.muted_foreground));
            }
            if active {
                seg = shadows(seg.fill(c.keycap_fill), &t.shadows.keycap_shadow);
            }
            if !enabled {
                track = track.child(seg);
                continue;
            }
            if let Some(at) = stops.iter().position(|s| *s == i) {
                let (key, stops) = (key.to_owned(), stops.clone());
                seg = seg.on_key(move |_: &mut S, k: &KeyEvent, tx: &mut Tx| {
                    let last = stops.len() - 1;
                    let to = match k.key {
                        Key::Left => at.saturating_sub(1),
                        Key::Right => (at + 1).min(last),
                        Key::Home => 0,
                        Key::End => last,
                        _ => return false,
                    };
                    tx.focus(Self::segment_key(&key, stops[to]), true);
                    true
                });
            }
            let pick = on_pick.clone();
            // A finger reaches across the track's inset above and below, so the whole track
            // height presses; the strips stay inside the track, so they never cover what sits
            // above or below it. The width stays the segment's, so neighbours' hit boxes never
            // overlap. (React has no reach here at all; a mouse gets none.)
            let hit_h = if coarse() { seg_h + 2.0 * inset } else { 0.0 };
            seg = reach_press(seg, 0.0, seg_h, 0.0, hit_h, move |s: &mut S, _: &mut Tx| pick(s, i));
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
        // 44 px on a coarse pointer, as the panel field is, so a finger reaches it.
        .h(if coarse() { TOUCH_TARGET } else { 28.0 })
        .px(11.0)
        .center()
        .radius(6.0)
        .border(1.0, c.border)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            text(label)
                .font(TEXT_XS)
                .color(if pressed { c.foreground } else { c.muted_foreground }),
        );
    e = if pressed {
        e.fill(c.foreground.alpha(0.1))
    } else {
        // `hover:bg-foreground/[0.03] active:bg-foreground/[0.08]`: the press overlay stacks on
        // the hover one, as a quiet icon button's does.
        e.hover(c.foreground.alpha(0.03)).press(c.foreground.alpha(QUIET_PRESS - 0.03))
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
    field(t, edit, placeholder, coarse, h, false)
}

/// [`panel_field`] that may be off: while `disabled` it takes the [`panel_field_disabled`] look
/// and never the hover edge. Prefer this to `.disabled(..)` on a built field: Rune paints a hover
/// border whether or not the element is disabled, so a field built live and then disabled would
/// still light up under the pointer.
pub fn panel_field_state(t: &Tokens, edit: &TextEdit, placeholder: &str, coarse: bool, disabled: bool) -> El {
    field(t, edit, placeholder, coarse, if coarse { 44.0 } else { 32.0 }, disabled)
}

fn field(t: &Tokens, edit: &TextEdit, placeholder: &str, coarse: bool, h: f32, disabled: bool) -> El {
    let c = &t.colors;
    let font = if coarse { TEXT_BASE } else { TEXT_XS };
    let e = text_input(edit, font)
        .single_line()
        .align_y(rune::Align::Center)
        .h(h)
        .label(placeholder.to_owned())
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .px(11.0)
        .radius(8.0)
        .fill(c.card);
    if disabled {
        return e.disabled(true).border(1.0, c.border).opacity(0.6);
    }
    e.border(1.0, c.border.alpha(0.6))
        // `not-disabled:not-focus-within:hover:border-field-border`: the focus ring draws over
        // the edge while focused, so the hover edge only shows at rest.
        .hover_border(c.field_border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
}

/// The edge of a text field that stands on a card: 3:1 against it at rest, the focus ring over it
/// while it is typed in.
pub(crate) fn field_edge(t: &Tokens, field: El) -> El {
    field.border(1.0, t.colors.field_border).focus_within_ring(1.0, -1.0, t.colors.focus_ring)
}

/// A [`panel_field`] (or [`panel_field_h`]) that is disabled: `disabled:border-border
/// disabled:opacity-60`, a full `border` edge under 60 % opacity so it still reads as a field,
/// with no hover edge (the hover border is repainted in `border`, since the built field already
/// carries one). [`panel_field_state`] builds it disabled from the start.
pub fn panel_field_disabled(t: &Tokens, field: El) -> El {
    let c = &t.colors;
    field.disabled(true).border(1.0, c.border).hover_border(c.border).opacity(0.6)
}

/// A quiet icon button: a muted glyph and a faint foreground wash on hover, a deeper one while
/// pressed (the two add up to [`QUIET_PRESS`] over the surface). Size stays at the call site
/// ([`panel_icon_button`] is the 28 px one). [`quiet_icon_button_press`] also reaches
/// [`QUIET_HIT`] of height (44 px on a coarse pointer) round a smaller button.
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

/// The hit height a quiet icon button reaches for the current pointer.
pub fn quiet_hit() -> f32 {
    if coarse() { TOUCH_TARGET } else { QUIET_HIT }
}

/// [`quiet_icon_button`] that presses with `on_press` across [`quiet_hit`] of height centred
/// on it, though it draws `side` px: the 28 px look on a 36 px reach (44 px on a coarse
/// pointer). The reach is vertical only: these buttons sit 2 px apart in header rows, so a
/// sideways reach would take presses meant for the neighbour (React's
/// `QUIET_ICON_BUTTON_CLASS` has no reach at all). A button with room either side widens its
/// reach through [`quiet_icon_button_press_reach`]. Its footprint stays `side`, so neighbours
/// don't move.
pub fn quiet_icon_button_press<S: 'static>(
    t: &Tokens,
    glyph: &'static Icon,
    label: impl Into<String>,
    side: f32,
    glyph_size: f32,
    on_press: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    quiet_icon_button_press_reach(t, glyph, label, side, glyph_size, 0.0, on_press)
}

/// [`quiet_icon_button_press`] that also reaches `reach_x` px left and right of the button, for
/// one with that much free room either side (no neighbour within `reach_x`).
pub fn quiet_icon_button_press_reach<S: 'static>(
    t: &Tokens,
    glyph: &'static Icon,
    label: impl Into<String>,
    side: f32,
    glyph_size: f32,
    reach_x: f32,
    on_press: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    let hit = quiet_hit();
    reach_press(quiet_icon_button(t, glyph, label, side, glyph_size), side, side, side + 2.0 * reach_x.max(0.0), hit, on_press)
}

/// [`panel_icon_button`] reaching [`quiet_hit`] of height: see [`quiet_icon_button_press`].
pub fn panel_icon_button_press<S: 'static>(
    t: &Tokens,
    glyph: &'static Icon,
    label: impl Into<String>,
    on_press: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    quiet_icon_button_press(t, glyph, label, 28.0, 14.0, on_press)
}

/// [`panel_icon_toggle`] reaching [`quiet_hit`] of height: see [`quiet_icon_button_press`].
pub fn panel_icon_toggle_press<S: 'static>(
    t: &Tokens,
    glyph: &'static Icon,
    label: impl Into<String>,
    on: bool,
    on_press: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    reach_press(panel_icon_toggle(t, glyph, label, on), 28.0, 28.0, 28.0, quiet_hit(), on_press)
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

/// The 40 px panel header: a [`LABEL_SECTION`] title (`.label-section`, 12 px medium on a 1.4
/// line) at the start, `actions` at the end.
pub fn panel_header(t: &Tokens, title: impl Into<String>, actions: Vec<El>) -> El {
    row()
        .h(40.0)
        .items_center()
        .justify_between()
        .pl(16.0)
        .pr(6.0)
        .child(
            text(title.into())
                .font(LABEL_SECTION)
                .color(t.colors.foreground)
                .role("heading"),
        )
        .child(row().children(actions))
}

#[cfg(test)]
#[path = "panel_styles_tests.rs"]
mod tests;
