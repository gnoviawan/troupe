//! The rows of a form in a card: a title with its control, the outlined value picker and its menu,
//! the text field, the small button, and the quiet or red line under one.

use rune::{El, ScrollSpec, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::ThinBar as _;
use ui::overlay::{Menu, MenuItem, MobileSheet};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

/// The design's `fade`: a long name fades over its last 24 px instead of ending in "…".
pub(super) const FADE: f32 = 2.0;

/// A form on a phone: a sheet with its title in the middle and the ✕ as the way out. `body` scrolls,
/// and `foot` stays under it, below a rule: what went wrong, then the one button that goes on.
#[allow(clippy::too_many_arguments)]
pub(super) fn phone_form(
    t: &'static Tokens,
    key: &str,
    title: &str,
    window: (f32, f32),
    body: Vec<El>,
    foot: Vec<El>,
    close: impl Fn(&mut State) + Clone + 'static,
    layer: &mut Vec<El>,
) {
    let form = col()
        .key(format!("{key}-body"))
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(18.0)
        .px(28.0)
        .pt(4.0)
        .pb(16.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .children(body)
        .thin_bar(t);
    let rule = el().h(0.5).w_full().fill(t.colors.border).a11y_hidden();
    let foot = col().key(format!("{key}-foot")).w_full().px(28.0).pt(12.0).gap(8.0).children(foot);
    MobileSheet::new(key, title)
        .open(true)
        .fill()
        .close_button()
        .child(col().w_full().shrink().min_h(0.0).child(form).child(rule).child(foot))
        .on_close(close)
        .build(t, window, layer);
}

/// `out` with its press handler, left off while it is `locked`: Rune still runs the handler of a
/// disabled control.
pub(super) fn pressed(out: El, locked: bool, press: impl Fn(&mut State) + 'static) -> El {
    if locked { out } else { out.on_press(move |s: &mut State| press(s)) }
}

/// The design's `sel`: a value in a 28 px outlined box that opens a menu. `key` anchors it.
#[allow(clippy::too_many_arguments)]
pub(super) fn picker(
    t: &'static Tokens,
    key: &str,
    name: &str,
    value: &str,
    open: bool,
    locked: bool,
    phone: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    pressed(picker_box(t, key, name, value, open, locked, phone), locked, press)
}

/// [`picker`] before it opens anything.
pub(super) fn picker_box(t: &'static Tokens, key: &str, name: &str, value: &str, open: bool, locked: bool, phone: bool) -> El {
    let c = &t.colors;
    let size = if phone { 15.0 } else { 12.0 };
    let out = row()
        .key(key.to_owned())
        .role("combobox")
        .label(format!("{name}: {value}"))
        .expanded(open)
        .h(if phone { 44.0 } else { 28.0 })
        .pl(11.0)
        .pr(9.0)
        .gap(6.0)
        .items_center()
        .shrink()
        .min_w(0.0)
        .radius(8.0)
        .border(1.0, c.field_border)
        .focusable(!locked)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(
            text(value.to_owned())
                .font(sans(size, 500.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate_fade_width(FADE)
                .shrink()
                .min_w(0.0),
        )
        .child(icon(&i::CHEVRONS_UP_DOWN, 14.0).color(c.muted_foreground).a11y_hidden());
    let out = if open { out.fill(c.foreground.alpha(0.06)) } else { out };
    if locked {
        out.disabled(true).opacity(0.6)
    } else {
        out.hover(c.foreground.alpha(0.04)).press(c.foreground.alpha(0.04))
    }
}

/// The menu a [`picker`] opens: one of `options`, the current one on the neutral fill.
#[allow(clippy::too_many_arguments)]
pub(super) fn choices(
    s: &State,
    t: &'static Tokens,
    overlay: &'static str,
    anchor: &str,
    name: &str,
    options: &[&str],
    picked: Option<usize>,
    layer: &mut Vec<El>,
    pick: impl Fn(&mut State, usize) + Clone + 'static,
) {
    choices_for(s, t, overlay, anchor, name, options, picked, false, layer, pick);
}

/// [`choices`] with the rows of a phone, 44 px tall and 15 px, when `touch`.
#[allow(clippy::too_many_arguments)]
pub(super) fn choices_for(
    s: &State,
    t: &'static Tokens,
    overlay: &'static str,
    anchor: &str,
    name: &str,
    options: &[&str],
    picked: Option<usize>,
    touch: bool,
    layer: &mut Vec<El>,
    pick: impl Fn(&mut State, usize) + Clone + 'static,
) {
    if !s.overlays.is_open(overlay) {
        return;
    }
    let mut menu = Menu::new(overlay).name(name).touch(touch).open(true).on_close(move |s: &mut State| s.close(overlay));
    for (n, option) in options.iter().enumerate() {
        let pick = pick.clone();
        menu = menu.item(MenuItem::new(*option).picked(picked == Some(n)).on_select(move |s: &mut State| {
            s.close(overlay);
            pick(s, n);
        }));
    }
    menu.overlay(t, layer, anchor);
}

/// One row of the card: its title on the left, with room for a control.
pub(super) fn line(t: &Tokens, title: &str, touch: bool) -> El {
    titled(t, title, 500.0, touch)
}

/// A row of one of the form's questions: its title is lighter than the question's own.
pub(super) fn part(t: &Tokens, title: &str, touch: bool) -> El {
    titled(t, title, 400.0, touch)
}

fn titled(t: &Tokens, title: &str, weight: f32, touch: bool) -> El {
    let words = text(title.to_owned()).font(sans(if touch { 15.0 } else { 12.0 }, weight, 16.0)).color(t.colors.foreground).grow(1.0);
    // One word has nowhere to wrap: the value beside it gives way, or it is drawn over the title.
    let words = if title.contains(' ') { words.shrink().wrap() } else { words.single_line().shrink_by(0.0) };
    row().w_full().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().child(words)
}

/// A text field or a text area of Crew: while it is typed in, a 2 px ring stands round it, as
/// round every other control here.
pub(super) fn ringed(t: &Tokens, field: El) -> El {
    field.focus_within_ring(2.0, 0.0, t.colors.focus_ring)
}

/// A small button of a form: 28 px tall for a mouse. For a finger it is 44 px tall and at least
/// 72 px wide, with 16 px on each side.
pub(super) fn small_button(t: &Tokens, button: Button, touch: bool) -> El {
    if touch { button.size(ButtonSize::Touch).build(t).min_w(72.0) } else { button.size(ButtonSize::Xs).build(t) }
}

/// What a side sheet takes away for good: red words without a ground, which start where the words of
/// the sheet do.
pub(super) fn removes(t: &Tokens, label: &str, off: bool, touch: bool) -> El {
    let button = Button::new(label).variant(ButtonVariant::Ghost).ink(t.colors.destructive).disabled(off);
    small_button(t, button, touch).shrink_by(0.0).ml(if touch { -16.0 } else { -8.0 })
}

/// What a row says where there is nothing to pick.
pub(super) fn value(t: &Tokens, words: &str, touch: bool) -> El {
    text(words.to_owned())
        .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 16.0))
        .color(t.colors.muted_foreground)
        .single_line()
        .truncate_fade_width(FADE)
        .shrink()
        .min_w(0.0)
}

/// What went wrong, under the control it is about.
pub(super) fn error(t: &Tokens, why: &str, touch: bool) -> El {
    text(why.to_owned())
        .role("alert")
        .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 18.0))
        .color(t.colors.destructive)
        .wrap()
}

/// A muted line under a control.
pub(super) fn note(t: &Tokens, words: &str, touch: bool) -> El {
    text(words.to_owned())
        .font(sans(if touch { 15.0 } else { 12.0 }, 400.0, if touch { 20.0 } else { 16.0 }))
        .color(t.colors.muted_foreground)
        .wrap()
}

/// The words under a row's control, in line with its title. They take the row's width: left to
/// their own, a long line runs out of the card instead of wrapping.
pub(super) fn under(child: El) -> El {
    row().w_full().px(14.0).pb(10.0).child(child.w_full())
}

/// The last row of a form: what most people never change, folded. While it is, `summary` says
/// how it stands.
pub(super) fn more(t: &Tokens, key: &str, open: bool, summary: Option<String>, touch: bool, press: impl Fn(&mut State) + 'static) -> El {
    let c = &t.colors;
    let glyph = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
    let mut head = row()
        .key(key.to_owned())
        .role("button")
        .label("More")
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .min_h(if touch { 44.0 } else { 32.0 })
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text("More").font(sans(if touch { 15.0 } else { 12.0 }, 500.0, 18.0)).color(c.foreground).single_line());
    if let Some(words) = summary.filter(|_| !open) {
        head = head.description(words.clone()).child(value(t, &words, touch).key(format!("{key}-summary")).pl(6.0));
    }
    row().w_full().px(14.0).py(if touch { 4.0 } else { 10.0 }).child(head.on_press(move |s: &mut State| press(s)))
}

/// The chevron row that unfolds the rest of a part.
pub(super) fn disclosure(t: &Tokens, key: &str, label: &str, open: bool, touch: bool) -> El {
    let c = &t.colors;
    let glyph = if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT };
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .min_h(if touch { 44.0 } else { 32.0 })
        .grow(1.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .hover(c.row_hover)
        .child(icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(text(label.to_owned()).font(sans(if touch { 15.0 } else { 12.0 }, 400.0, 18.0)).color(c.secondary_foreground))
}
