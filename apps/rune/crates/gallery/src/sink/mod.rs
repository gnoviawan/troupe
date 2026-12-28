//! The kitchen sink: every `ui` primitive (`base/`, `overlay/`) and the foundations they stand on,
//! on one scrolling page, drawn with the real components and tokens. It is evidence, not a
//! deliverable: a cell that only looks right with a tweak shows the system's problem, so no cell
//! carries its own styling. Sections follow the order a reader checks a system in: colour by
//! job, type, shape, motion, icons, components, then one screen built from all of it.

pub(crate) mod agents;
mod color;
mod components;
pub(crate) mod composer;
mod composer_notices;
mod launcher;
pub(crate) mod menus;
mod motion;
pub(crate) mod prompts;
mod selector;
mod shape;
mod together;
mod type_;

#[cfg(test)]
mod tests;

use rune::{El, col, row, text};
use theme::Tokens;
use ui::type_::{TEXT_XS, sans};
use ui::*;

use crate::{Ctx, State};

pub fn page(c: &Ctx) -> El {
    let t = c.t;
    let narrow = c.window.0 < 720.0;
    col()
        .key("sink")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(
            col()
                .w_full()
                .max_w(1240.0)
                .padding(if narrow { 16.0 } else { 32.0 })
                .gap(48.0)
                .child(header(c, "Troupe on Rune · kitchen sink", "Every primitive of the Rune client in one place. Switch the theme to check both appearances."))
                .child(section(t, "Colour by job", "Each text role on each surface it sits on, with its contrast measured from the drawn colours. Under 4.5:1 is marked.", color::section(c)))
                .child(section(t, "Type", "The ramp the components use, each style on a sentence from the product.", type_::section(c)))
                .child(section(t, "Shape", "Radii on boxes of one size, nested as the product nests them, and the elevation ladder on the page.", shape::section(c)))
                .child(section(t, "Motion", "One tile per duration and easing. Press a tile to play it; nothing loops.", motion::section(c)))
                .child(section(t, "Icons", "Every icon of components/icons at the 16 px the product draws.", icons(c)))
                .child(section(t, "Components", "Every primitive in ui/src/base and ui/src/overlay with the states it has. Triggers open their surfaces.", components::section(c)))
                .child(section(t, "Agent and model panel", "The composer's selector in each of its states, on sample data. Presses do nothing here.", selector::section(c)))
                .child(section(t, "Agents tray", "Subagents and the ones they started, as the chat shows them above its composer and in the phone's sheet.", agents::section(c)))
                .child(section(t, "Composer", "The chat composer in the states of its shell: one line while it is empty, two with content.", composer::section(c)))
                .child(section(t, "Composer menus", "What opens over the composer: slash commands, mentions and their panels, then the Add, mode and connectors menus, which a press opens.", menus::section(c)))
                .child(section(t, "Prompts", "What waits on the user above or in place of the composer: permission, questions, a form or a link, consents and the automation suggestion.", prompts::section(c, &mut c.layer.borrow_mut())))
                .child(section(t, "Together", "One chat pane built only from the parts above. Plain markup marks a part the system has no component for.", together::section(c))),
        )
}

/// The page title, one line under it, and the Dark and Light switch.
pub(crate) fn header(c: &Ctx, title: &str, about: &str) -> El {
    let t = c.t;
    let theme = |label: &'static str, light: bool| {
        let on = c.s.light == light;
        Button::new(label)
            .variant(if on { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
            .size(ButtonSize::Sm)
            .build(t)
            .key(format!("sink-theme-{label}"))
            .on_press(move |s: &mut State| s.light = light)
    };
    row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(title.to_owned()).font(sans(20.0, 600.0, 28.0)).color(t.colors.foreground).role("heading"))
                .child(
                    text(about.to_owned())
                        .font(TEXT_XS)
                        .color(t.colors.muted_foreground)
                        .wrap(),
                ),
        )
        .child(
            row().gap(4.0).child(theme("Dark", false)).child(theme("Light", true)).child(
                Button::new("Touch")
                    .variant(if c.s.coarse { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
                    .size(ButtonSize::Sm)
                    .build(t)
                    .key("sink-touch")
                    .on_press(|s: &mut State| s.coarse = !s.coarse),
            ),
        )
}

/// A titled block: the name, one line on what it shows, then the body.
pub(crate) fn section(t: &Tokens, title: &str, about: &str, body: El) -> El {
    col()
        .w_full()
        .gap(16.0)
        .child(
            col()
                .gap(4.0)
                .pb(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.colors.border)
                .child(text(title.to_owned()).font(sans(16.0, 600.0, 24.0)).color(t.colors.foreground).role("heading"))
                .child(text(about.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground).wrap()),
        )
        .child(body)
}

/// A cell: a small mono name in the corner, then what it holds.
pub(crate) fn cell(t: &Tokens, name: &str, body: El) -> El {
    col()
        .gap(10.0)
        .min_w(0.0)
        .child(text(name.to_owned()).font(ui::type_::MONO_XS).color(t.colors.muted_foreground))
        .child(body)
}

/// WCAG contrast of `fg` over `bg`, both drawn opaque over `under`.
pub(crate) fn contrast(fg: rune::Color, bg: rune::Color, under: rune::Color) -> f32 {
    let flat = under.mix(bg, bg.a).alpha(1.0);
    let ink = flat.mix(fg, fg.a).alpha(1.0);
    let (a, b) = (flat.luminance(), ink.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn icons(c: &Ctx) -> El {
    let t = c.t;
    let mut seen: Vec<*const rune::Icon> = Vec::new();
    let mut grid = row().w_full().flex_wrap().gap(4.0);
    for (name, glyph) in theme::icons::all() {
        let ptr = *glyph as *const rune::Icon;
        if seen.contains(&ptr) {
            continue;
        }
        seen.push(ptr);
        grid = grid.child(
            col()
                .w(96.0)
                .h(64.0)
                .gap(6.0)
                .items_center()
                .justify_center()
                .radius(8.0)
                .hover(t.colors.row_hover)
                .label((*name).to_owned())
                .child(rune::icon(glyph, 16.0).color(t.colors.foreground))
                .child(text((*name).to_owned()).font(sans(12.0, 400.0, 16.0)).color(t.colors.muted_foreground).truncate().max_w(88.0)),
        );
    }
    let count = seen.len();
    col().w_full().gap(8.0).child(caption(t, &format!("{count} icons, aliases drawn once."))).child(grid)
}

pub(crate) fn caption(t: &Tokens, s: &str) -> El {
    text(s.to_owned()).font(TEXT_XS).color(t.colors.muted_foreground).wrap()
}
