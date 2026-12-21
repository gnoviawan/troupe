//! Shape: the radius scale on boxes of one size, the nesting the product uses (an input in a card,
//! a card in a dialog), and the elevation ladder on the page it lifts from.

use rune::{Color, El, Shadow, col, row, text};
use theme::Tokens;
use ui::paint::shadows;
use ui::type_::{MONO_XS, TEXT_XS};

use super::{caption, cell};
use crate::Ctx;

/// Tailwind's `rounded-sm/md/lg` read `--radius` (`tailwind.config.ts`): lg is the token, md and
/// sm step 2 and 4 px below it.
fn radii(t: &Tokens) -> [(&'static str, f32); 3] {
    let r = t.numbers.radius;
    [("rounded-sm", r - 4.0), ("rounded-md", r - 2.0), ("rounded-lg", r)]
}

fn swatch(t: &Tokens, name: &str, radius: f32) -> El {
    col()
        .gap(6.0)
        .child(col().w(96.0).h(64.0).radius(radius).fill(t.colors.muted).border(1.0, t.colors.border))
        .child(text(format!("{name} · {radius} px")).font(MONO_XS).color(t.colors.muted_foreground))
}

/// An outer box of `outer` px radius with `padding`, holding one of `inner` px: the inner radius
/// should be the outer minus the padding when the padding is the smaller.
fn nest(t: &Tokens, label: &str, outer: f32, padding: f32, inner: f32, outer_fill: Color, inner_fill: Color) -> El {
    let want = (outer - padding).max(0.0);
    let note = if padding < outer && (inner - want).abs() > 0.5 { format!("inner {inner} px, outer − padding is {want} px") } else { format!("inner {inner} px") };
    col()
        .gap(6.0)
        .child(
            col()
                .w(200.0)
                .padding(padding)
                .radius(outer)
                .fill(outer_fill)
                .border(1.0, t.colors.border)
                .child(col().w_full().h(48.0).radius(inner).fill(inner_fill).border(1.0, t.colors.border)),
        )
        .child(text(label.to_owned()).font(TEXT_XS).color(t.colors.foreground))
        .child(text(format!("outer {outer} px, padding {padding} px, {note}")).font(MONO_XS).color(t.colors.muted_foreground).wrap().max_w(220.0))
}

fn ladder(t: &Tokens) -> El {
    let s = &t.shadows;
    let steps: [(&str, &[Shadow], Color); 6] = [
        ("elevation-sm · cards", &s.elevation_sm, t.colors.card),
        ("elevation-md · popover, menu", &s.elevation_md, t.colors.popover),
        ("elevation-lg · dialog", &s.elevation_lg, t.colors.popover),
        ("elevation-xl · sheet", &s.elevation_xl, t.colors.popover),
        ("elevation-2xl · palette", &s.elevation_2xl, t.colors.popover),
        ("elevation-menu", &s.elevation_menu, t.colors.popover),
    ];
    let mut line = row().w_full().flex_wrap().gap(24.0).padding(24.0).radius(12.0).fill(t.colors.background).border(1.0, t.colors.border);
    for (name, list, fill) in steps {
        line = line.child(
            col()
                .gap(8.0)
                .child(shadows(col().w(120.0).h(72.0).radius(t.numbers.radius).fill(fill), list))
                .child(text(name).font(MONO_XS).color(t.colors.muted_foreground)),
        );
    }
    line
}

pub fn section(c: &Ctx) -> El {
    let t = c.t;
    let k = &t.colors;
    let r = t.numbers.radius;
    col()
        .w_full()
        .gap(28.0)
        .child(cell(t, "radius scale", row().flex_wrap().gap(16.0).children(radii(t).map(|(n, v)| swatch(t, n, v)))))
        .child(cell(
            t,
            "nesting",
            row()
                .flex_wrap()
                .gap(24.0)
                // Input (rounded-lg) in a card's 16 px padding (rounded-xl, 12 px).
                .child(nest(t, "Input in a card", 12.0, 16.0, r, k.card, k.background))
                // A menu row (8 px) in the menu shell (12 px) with 4 px padding.
                .child(nest(t, "Menu row in a menu", 12.0, 4.0, 8.0, k.popover, k.muted))
                // A card in a dialog's 24 px padding.
                .child(nest(t, "Card in a dialog", 16.0, 24.0, 12.0, k.popover, k.card)),
        ))
        .child(cell(t, "elevation ladder", ladder(t)))
        .child(caption(t, "Where the padding is larger than the outer radius the corners do not relate, and any inner radius is fine."))
}
