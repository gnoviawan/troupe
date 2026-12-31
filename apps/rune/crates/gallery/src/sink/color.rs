//! Colour by job: text roles on their surfaces with measured contrast, surfaces nested the way
//! the product nests them, borders on each surface, and the status colours as text and as fill.

use rune::{Color, El, col, row, text};
use theme::Tokens;
use ui::type_::{MONO_XS, TEXT_SM, TEXT_XS};

use super::{caption, cell, contrast};
use crate::Ctx;

/// (token, sentence from the product, the floor it must meet)
fn roles(t: &Tokens) -> [(&'static str, Color, &'static str, f32); 9] {
    let k = &t.colors;
    [
        ("foreground", k.foreground, "Add a health check", 4.5),
        ("secondary-foreground", k.secondary_foreground, "api-server", 4.5),
        ("muted-foreground", k.muted_foreground, "Started 2 min ago", 4.5),
        // WCAG exempts disabled text; the theme holds it to the 3:1 UI floor.
        ("disabled-foreground", k.disabled_foreground, "Read only", 3.0),
        ("primary", k.primary, "Open docs", 4.5),
        ("destructive", k.destructive, "Push rejected", 4.5),
        ("success", k.success, "Tests passed", 4.5),
        ("warning", k.warning, "Needs review", 4.5),
        ("connection", k.connection, "Renamed", 4.5),
    ]
}

fn surfaces(t: &Tokens) -> [(&'static str, Color); 6] {
    let k = &t.colors;
    [
        ("background", k.background),
        ("card", k.card),
        ("popover", k.popover),
        ("secondary", k.secondary),
        ("muted", k.muted),
        ("rail-ground", k.rail_ground),
    ]
}

/// The ratio under a swatch: muted when it passes, the destructive ink with its floor when not.
fn ratio(t: &Tokens, value: f32, floor: f32) -> El {
    let pass = value >= floor;
    text(if pass { format!("{value:.2}:1") } else { format!("{value:.2}:1 < {floor}") })
        .font(MONO_XS)
        .color(if pass { t.colors.muted_foreground } else { t.colors.destructive })
}

fn text_on_surfaces(t: &Tokens) -> El {
    let page = t.colors.background;
    let mut rows = col().w_full().gap(20.0);
    for (role, ink, sentence, floor) in roles(t) {
        let mut swatches = row().w_full().flex_wrap().gap(8.0);
        for (surface, fill) in surfaces(t) {
            let value = contrast(ink, fill, page);
            swatches = swatches.child(
                col()
                    .w(168.0)
                    .gap(4.0)
                    .child(
                        col()
                            .w_full()
                            .h(52.0)
                            .px(10.0)
                            .justify_center()
                            .gap(2.0)
                            .radius(8.0)
                            .fill(fill)
                            .border(1.0, t.colors.border)
                            .child(text(sentence).font(TEXT_SM).color(ink).truncate())
                            .child(text(surface).font(MONO_XS).color(t.colors.muted_foreground).truncate()),
                    )
                    .child(ratio(t, value, floor)),
            );
        }
        rows = rows.child(cell(t, role, swatches));
    }
    rows
}

/// Page, then raised, then what sits inside it, with the step between each pair.
fn nested(t: &Tokens) -> El {
    let k = &t.colors;
    let step = |a: Color, b: Color| contrast(b, a, k.background);
    let inner = |name: &str, fill: Color, parent: Color| {
        col()
            .grow(1.0)
            .min_w(120.0)
            .padding(12.0)
            .gap(4.0)
            .radius(8.0)
            .fill(fill)
            .child(text(name.to_owned()).font(TEXT_XS).color(k.foreground))
            .child(text(format!("{:.3}:1 to its parent", step(parent, fill))).font(MONO_XS).color(k.muted_foreground))
    };
    col()
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(12.0)
        .fill(k.background)
        .border(1.0, k.border)
        .child(text("background").font(TEXT_XS).color(k.foreground))
        .child(
            col()
                .w_full()
                .padding(16.0)
                .gap(12.0)
                .radius(12.0)
                .fill(k.card)
                .child(text(format!("card · {:.3}:1 to background", step(k.background, k.card))).font(TEXT_XS).color(k.foreground))
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(12.0)
                        .child(inner("popover", k.popover, k.card))
                        .child(inner("secondary", k.secondary, k.card))
                        .child(inner("muted", k.muted, k.card)),
                ),
        )
}

fn borders(t: &Tokens) -> El {
    let k = &t.colors;
    let mut line = row().w_full().flex_wrap().gap(8.0);
    for (surface, fill) in surfaces(t) {
        let value = contrast(k.border, fill, k.background);
        line = line.child(
            col()
                .w(168.0)
                .gap(4.0)
                .child(
                    col()
                        .w_full()
                        .h(40.0)
                        .radius(8.0)
                        .fill(fill)
                        .border(1.0, k.border)
                        .items_center()
                        .justify_center()
                        .child(text(surface).font(MONO_XS).color(k.muted_foreground)),
                )
                .child(text(format!("edge {value:.2}:1")).font(MONO_XS).color(k.muted_foreground)),
        );
    }
    line
}

/// Status as the product draws it: a word in its ink, and a fill with its own foreground.
fn status(t: &Tokens) -> El {
    let k = &t.colors;
    let fills = [
        ("primary-fill", k.primary_fill, k.primary_foreground, "Run task"),
        ("destructive-fill", k.destructive_fill, k.destructive_foreground, "Delete"),
        ("success-fill", k.success_fill, k.success_foreground, "Merged"),
        ("done-fill", k.done_fill, k.done_foreground, "Done"),
    ];
    let mut line = row().w_full().flex_wrap().gap(8.0);
    for (name, fill, ink, word) in fills {
        let value = contrast(ink, fill, k.background);
        line = line.child(
            col()
                .w(168.0)
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .h(32.0)
                        .radius(8.0)
                        .fill(fill)
                        .items_center()
                        .justify_center()
                        .child(text(word).font(TEXT_SM).color(ink)),
                )
                .child(text(name).font(MONO_XS).color(k.muted_foreground))
                .child(ratio(t, value, 4.5)),
        );
    }
    line
}

pub fn section(c: &Ctx) -> El {
    let t = c.t;
    col()
        .w_full()
        .gap(32.0)
        .child(text_on_surfaces(t))
        .child(cell(t, "nested surfaces", nested(t)))
        .child(cell(t, "border on each surface", borders(t)))
        .child(cell(t, "status as fill", status(t)))
        .child(caption(
            t,
            "Ratios composite each colour over the page in linear light, as Rune draws it; the web client composites in sRGB, so a translucent token can read a few hundredths apart.",
        ))
}
