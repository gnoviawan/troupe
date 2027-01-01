//! The slash and mention menu over the composer (`composer-menu.tsx`); `menu` decides its rows.

use rune::{El, Icon, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::glyphs;
use super::menu::{FILES, FOLDERS, Item, Row, Section};
use super::view::{Hooks, MenuView};
use crate::base::button::GHOST_PRESS;
use crate::base::diff_stat_counts::tabular;
use crate::overlay::menu::{MENU_HIGHLIGHT, PANEL_PAD, PANEL_ROW_PX, PANEL_ROW_RADIUS, PANEL_ROW_TALL, panel_divider, panel_label};
use crate::paint::pad;
use crate::pointer::{self, TOUCH_TARGET};
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};

/// The tallest the list grows before it scrolls.
const LIST_MAX: f32 = 256.0;
const GAP: f32 = 10.0;

fn glyph_of(Item { label, row, .. }: &Item) -> &'static Icon {
    match row {
        Row::Skill(_) => &i::SPARKLES,
        Row::Command { .. } if label.starts_with('$') => &i::SPARKLES,
        Row::Command { .. } => &glyphs::SLASH,
        Row::Notes | Row::Note(_) => &i::NOTE,
        Row::Conversations | Row::Chat(_) => &i::MESSAGE_SQUARE,
        Row::Explorer => &glyphs::FOLDER_TREE,
        Row::CanvasLayer(pick) if pick.selection => &i::LAYERS,
        Row::Canvas | Row::CanvasLayer(_) => &glyphs::FRAME,
        Row::Dir(_) | Row::UseFolder(_) => &i::FOLDER,
        Row::File(_) => &i::FILE_CODE,
        Row::Config { .. } | Row::Mode { .. } => &i::SLIDERS,
    }
}

/// A category of the mention root: its panel opens from a taller row with a tile.
fn is_category(item: &Row) -> bool {
    matches!(item, Row::Conversations | Row::Notes | Row::Explorer | Row::Canvas)
}

fn menu_row<S: 'static>(t: &'static Tokens, key: &str, n: usize, item: &Item, lit: bool, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let coarse = pointer::coarse();
    let category = is_category(&item.row);
    let quiet = if lit { c.foreground } else { c.muted_foreground };
    let small = small(coarse);
    let detail = |s: &str| text(s.to_owned()).font(small).color(quiet).truncate();
    let glyph = icon(glyph_of(item), 14.0);
    let mut e = row()
        .key(format!("{key}-row-{n}"))
        .w_full()
        .min_h(if coarse || category { PANEL_ROW_TALL } else { 32.0 })
        .px(PANEL_ROW_PX)
        .py(if coarse { 4.0 } else { 0.0 })
        .gap(GAP)
        .items_center()
        .radius(PANEL_ROW_RADIUS)
        .role("option")
        .child(if category {
            row().size(28.0, 28.0).center().radius(8.0).fill(c.muted).child(glyph.color(c.foreground))
        } else {
            glyph.color(quiet)
        });
    if lit {
        e = e.fill(c.foreground.alpha(MENU_HIGHLIGHT));
    }
    if matches!(&item.row, Row::Dir(entry) | Row::File(entry) if entry.ignored) {
        e = e.opacity(0.5);
    }
    let name = text(item.label.clone()).font(small).color(c.foreground).truncate();
    e = match &item.description {
        Some(d) if category => e.child(col().grow(1.0).min_w(0.0).child(name).child(detail(d))),
        // The folder's path sits at the row's end: the title over it already names the folder.
        Some(d) if matches!(item.row, Row::UseFolder(_)) => e.child(name).child(el().grow(1.0)).child(detail(d).shrink()),
        description => {
            let hint = match &item.row {
                Row::Command { hint: Some(hint), .. } => Some(detail(hint)),
                _ => None,
            };
            let rest = description.as_ref().map_or_else(|| el().grow(1.0), |d| detail(d).shrink().grow(1.0));
            e.child(name).children(hint).child(rest)
        }
    };
    if let Row::Chat(chat) = &item.row {
        e = e.child(
            text(format!("{} · {}", chat.agent.as_deref().unwrap_or("Agent"), chat.age))
                .key(format!("{key}-row-{n}-meta"))
                .font(tabular(small))
                .color(quiet),
        );
    }
    if item.row.selected() {
        e = e.child(icon(&i::CHECK, 14.0).color(c.foreground));
    }
    if category || matches!(item.row, Row::Dir(_)) {
        e = e.child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground));
    }
    let (pick, hover, picked) = (hooks.pick.clone(), hooks.hover.clone(), item.clone());
    e.on_press(move |s: &mut S, tx: &mut Tx| pick(s, &picked, tx))
        .on_hover(move |s: &mut S| hover(s, n))
}

/// Whether a line parts `section` from the one above. Files and folders are one search result,
/// and a canvas selection is part of its page.
fn parted(above: &Section, section: &Section) -> bool {
    let file_hits = |s: &Section| matches!(s.heading.as_deref(), Some(FILES | FOLDERS));
    let layers = matches!(section.items.first(), Some(Item { row: Row::CanvasLayer(_), .. }));
    section.heading.is_some() && !layers && !(file_hits(above) && file_hits(section))
}

/// The size of a row's words and of what stands beside them.
fn small(coarse: bool) -> rune::TextStyle {
    if coarse { TEXT_TOUCH } else { TEXT_XS }
}

fn notice(t: &Tokens, words: &str) -> El {
    pad(col().w_full(), [6.0, PANEL_ROW_PX, 6.0, PANEL_ROW_PX]).child(text(words.to_owned()).font(small(pointer::coarse())).color(t.colors.muted_foreground).wrap())
}

/// The drilled panel's title and folder; a press anywhere on it goes back.
fn back_row<S: 'static>(t: &'static Tokens, key: &str, title: &str, crumb: &str, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    let coarse = pointer::coarse();
    let back = hooks.back.clone();
    row()
        .key(format!("{key}-menu-back"))
        .w_full()
        .min_h(if coarse { TOUCH_TARGET } else { 32.0 })
        .px(PANEL_ROW_PX)
        .gap(GAP)
        .items_center()
        .radius(PANEL_ROW_RADIUS)
        .hover(c.foreground.alpha(MENU_HIGHLIGHT))
        .press(c.foreground.alpha(GHOST_PRESS))
        .role("button")
        .label("Back")
        .child(icon(&i::CHEVRON_LEFT, 14.0).color(c.muted_foreground))
        .child(text(title.to_owned()).font(if coarse { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM }).color(c.foreground))
        .child(text(crumb.to_owned()).font(small(coarse)).color(c.muted_foreground).truncate().shrink())
        .on_press(move |s: &mut S, tx: &mut Tx| back(s, tx))
}

pub(super) fn menu_surface<S: 'static>(t: &'static Tokens, key: &str, menu: &MenuView, hooks: &Hooks<S>) -> El {
    let mut list = col()
        .key(format!("{key}-list"))
        .w_full()
        .max_h(LIST_MAX)
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false });
    // A last line about what is not listed stays in view under the rows.
    let (sections, more) = match menu.sections.split_last() {
        Some((last, rest)) if last.is_note() && rest.iter().any(|s| !s.items.is_empty()) => (rest, last.notice.as_deref()),
        _ => (&menu.sections[..], None),
    };
    let mut n = 0;
    for (s, section) in sections.iter().enumerate() {
        let mut group = col().key(format!("{key}-section-{s}")).w_full();
        if s > 0 && parted(&sections[s - 1], section) {
            group = group.child(panel_divider(t).key(format!("{key}-divider-{s}")));
        }
        group = group.children(section.heading.clone().map(|h| panel_label(t, h, pointer::coarse()))).children(section.notice.as_deref().map(|words| notice(t, words)));
        for item in &section.items {
            group = group.child(menu_row(t, key, n, item, n == menu.highlight, hooks));
            n += 1;
        }
        list = list.child(group);
    }
    if n == 0 && menu.sections.iter().all(|s| s.notice.is_none()) {
        list = list.child(notice(t, menu.empty));
    }
    // A press on its heading or edge is the menu's: through it, it would take focus from the field,
    // which closes the menu.
    let surface = col()
        .key(format!("{key}-menu"))
        .role("listbox")
        .w_full()
        .padding(PANEL_PAD)
        .cursor(rune::Cursor::Default)
        .on_press(|_: &mut S| {})
        .focusable(false)
        .preserve_focus_on_press(true);
    crate::overlay::popover_surface(t, surface, 12.0)
        .children(menu.title.as_deref().map(|title| back_row(t, key, title, &menu.crumb, hooks)))
        .child(list.thin_bar(t))
        .children(more.map(|words| notice(t, words).key(format!("{key}-more"))))
}
