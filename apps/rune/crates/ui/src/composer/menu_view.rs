//! The slash and mention menu over the composer (`composer-menu.tsx`); `menu` decides its rows.

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::menu::{Item, Row};
use super::view::{Hooks, MenuView};
use crate::paint::pad;
use crate::type_::{TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_SEMIBOLD};

fn menu_row<S: 'static>(t: &'static Tokens, key: &str, n: usize, item: &Item, lit: bool, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let (glyph, tint, drill): (Option<&'static rune::Icon>, _, bool) = match &item.row {
        Row::Skill(_) => (Some(&i::SPARKLES), c.primary, false),
        Row::Command { .. } => (Some(&i::TERMINAL), c.muted_foreground, false),
        Row::Notes | Row::Note(_) => (
            Some(&i::NOTE),
            c.muted_foreground,
            matches!(item.row, Row::Notes),
        ),
        Row::Conversations | Row::Chat(_) => (
            Some(&i::MESSAGE_SQUARE),
            c.muted_foreground,
            matches!(item.row, Row::Conversations),
        ),
        Row::Explorer => (Some(&i::FOLDER), c.muted_foreground, true),
        Row::Canvas => (Some(&i::CANVAS), c.muted_foreground, true),
        Row::CanvasLayer(_) => (Some(&i::LAYERS), c.muted_foreground, false),
        Row::Dir(_) => (Some(&i::FOLDER), c.muted_foreground, true),
        Row::UseFolder(_) => (Some(&i::FOLDER), c.muted_foreground, false),
        Row::File(_) => (Some(&i::FILE), c.muted_foreground, false),
        Row::Config { .. } | Row::Mode { .. } => (Some(&i::SLIDERS), c.muted_foreground, false),
    };
    let dimmed = matches!(&item.row, Row::Dir(e) | Row::File(e) if e.ignored);
    let tile = matches!(item.row, Row::Conversations | Row::Notes | Row::Explorer | Row::Canvas);
    let mut e = row()
        .key(format!("{key}-row-{n}"))
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .role("option");
    if lit {
        e = e.fill(c.foreground.alpha(0.06));
    }
    if let Some(g) = glyph {
        let glyph = icon(g, 14.0).color(if tile { c.foreground } else { tint });
        e = e.child(if tile {
            row().w(24.0).h(24.0).center().radius(6.0).fill(c.muted).child(glyph)
        } else {
            glyph
        });
    }
    e = e.child(
        text(item.label.clone())
            .font(TEXT_XS_MEDIUM)
            .color(if dimmed { c.muted_foreground } else { c.foreground })
            .truncate(),
    );
    if let Row::Command { hint: Some(hint), .. } = &item.row {
        e = e.child(
            text(hint.clone())
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .truncate(),
        );
    }
    if let Some(d) = &item.description {
        e = e.child(
            text(d.clone())
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .truncate()
                .shrink()
                .grow(1.0),
        );
    } else {
        e = e.child(el().grow(1.0));
    }
    if let Row::Chat(chat) = &item.row {
        e = e.child(
            text(format!("{} · {}", chat.agent.as_deref().unwrap_or("Agent"), chat.age))
                .key(format!("{key}-row-{n}-meta"))
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    }
    if item.row.selected() {
        e = e.child(icon(&i::CHECK, 14.0).color(c.foreground));
    }
    if drill {
        e = e.child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground));
    }
    let (pick, hover, picked) = (hooks.pick.clone(), hooks.hover.clone(), item.clone());
    e.on_press(move |s: &mut S, tx: &mut rune::Tx| pick(s, &picked, tx))
        .on_hover(move |s: &mut S| hover(s, n))
}

pub(super) fn menu_surface<S: 'static>(t: &'static Tokens, key: &str, menu: &MenuView, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let mut list = col()
        .key(format!("{key}-list"))
        .w_full()
        .max_h(256.0)
        .scroll(rune::ScrollSpec { stick_bottom: false });
    let mut n = 0;
    for (s, section) in menu.sections.iter().enumerate() {
        let mut group = col().key(format!("{key}-section-{s}")).w_full();
        if let Some(h) = &section.heading {
            group = group.child(pad(
                text(h.clone()).font(TEXT_XS_MEDIUM).color(c.muted_foreground),
                [8.0, 8.0, 4.0, 8.0],
            ));
        }
        if let Some(notice) = &section.notice {
            group = group.child(pad(
                text(notice.clone()).font(TEXT_XS).color(c.muted_foreground),
                [6.0, 8.0, 6.0, 8.0],
            ));
        }
        for item in &section.items {
            group = group.child(menu_row(t, key, n, item, n == menu.highlight, hooks));
            n += 1;
        }
        list = list.child(group);
    }
    if n == 0 && menu.sections.iter().all(|s| s.notice.is_none()) {
        list = list.child(pad(
            text(menu.empty).font(TEXT_XS).color(c.muted_foreground),
            [6.0, 8.0, 6.0, 8.0],
        ));
    }
    let mut surface = crate::overlay::popover_surface(
        t,
        pad(col().key(format!("{key}-menu")).role("listbox").w_full(), [4.0; 4]),
        12.0,
    );
    if let Some(title) = &menu.title {
        let back = hooks.back.clone();
        surface = surface.child(
            row()
                .key(format!("{key}-menu-back"))
                .min_h(44.0)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .role("button")
                .label("Back")
                .child(icon(&i::CHEVRON_LEFT, 12.0).color(c.foreground))
                .child(text(title.clone()).font(TEXT_XS_SEMIBOLD).color(c.foreground))
                .child(
                    text(menu.crumb.clone())
                        .font(TEXT_XS)
                        .color(c.muted_foreground)
                        .truncate()
                        .shrink(),
                )
                .on_press(move |s: &mut S, tx: &mut rune::Tx| back(s, tx)),
        );
    }
    surface.child(list)
}
