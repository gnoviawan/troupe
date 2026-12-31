//! The add menu (`AddNodeMenu.tsx`): "Search steps" over the kinds by group, "No step
//! matches." when the search leaves none, Enter takes the top match. Desktop opens a 240 px
//! menu at the "+" that asked (above the toolbar's "+"); the phone opens a bottom sheet titled
//! "Add a step".

use ui::glass::Float as _;
use ui::overlay::FieldMenu as _;
use model::automations::NodeKind;
use model::automations::kinds::{self, Group};
use rune::{El, col, el, icon, row, text, text_input};
use theme::Tokens;
use ui::automations::{glyph, kind_icon};
use ui::type_::{LABEL_SECTION, TEXT_BASE, TEXT_SM, TEXT_TOUCH, TEXT_XS, TITLE};

use crate::State;
use crate::automation_editor::EditorUi;

/// `w-60`.
const MENU_W: f32 = 240.0;
/// The 40 px search band over `max-h-80` of rows.
const BAND_H: f32 = 40.0;
const LIST_MAX_H: f32 = 320.0;
/// A group label (`label-panel px-2 pb-1 pt-2`), a row (`min-h-8`, 44 on the phone) and the
/// empty state (`py-3` of `text-xs`).
const LABEL_H: f32 = 8.0 + 16.8 + 4.0;
const ROW_H: [f32; 2] = [32.0, 44.0];
const EMPTY_H: f32 = 12.0 + 16.0 + 12.0;
/// Radix's `sideOffset` and collision padding.
const GAP: f32 = 4.0;
const EDGE: f32 = 8.0;
/// The Issues dock under the canvas, which a menu opened low on the canvas may cover.
const DOCK_H: f32 = 48.0;
/// The editor toolbar's width on a desktop, as it lays out: nine 28 px buttons in four groups.
const TOOLBAR_W: f32 = 316.0;
/// The toolbar's "+" left edge, from the toolbar's.
const PLUS_LEFT: f32 = 5.0;
/// From the stage's bottom to the toolbar's top (`bottom-3`, 28 px buttons in a 4 px shell).
const TOOLBAR_TOP: f32 = 12.0 + 28.0 + 8.0 + 2.0;

/// The rows' height for `groups`, capped at `max-h-80` (beyond it they scroll).
fn list_height(groups: &[(Group, Vec<NodeKind>)], phone: bool) -> f32 {
    if groups.is_empty() {
        return EMPTY_H + 8.0;
    }
    let rows: usize = groups.iter().map(|(_, k)| k.len()).sum();
    let h = 8.0 + groups.len() as f32 * LABEL_H + rows as f32 * ROW_H[usize::from(phone)];
    if phone { h } else { h.min(LIST_MAX_H) }
}

fn search_lens(s: &mut State) -> &mut rune::TextEdit {
    &mut s
        .session.automations
        .editor
        .as_mut()
        .expect("the editor is open")
        .add_query
}

fn rows(t: &Tokens, groups: &[(Group, Vec<NodeKind>)], phone: bool) -> Vec<El> {
    let c = &t.colors;
    let mut out = Vec::new();
    for (g, kinds) in groups {
        out.push(
            text(g.label())
                .font(LABEL_SECTION)
                .color(c.muted_foreground)
                .px(8.0)
                .pt(8.0)
                .pb(4.0),
        );
        for kind in kinds.iter().copied() {
            out.push(
                row()
                    .key(format!("automation-add-{}", kind.as_str()))
                    .role("menuitem")
                    .label(kinds::label(kind))
                    .w_full()
                    .min_h(ROW_H[usize::from(phone)])
                    .px(8.0)
                    .py(6.0)
                    .gap(8.0)
                    .radius(8.0)
                    .items_center()
                    .hover(c.foreground.alpha(ui::overlay::menu::MENU_HIGHLIGHT))
                    .press(c.foreground.alpha(ui::overlay::menu::MENU_PICKED))
                    .child(
                        icon(kind_icon(kind), if phone { 18.0 } else { 16.0 })
                            .color(c.muted_foreground),
                    )
                    .child(text(kinds::label(kind)).font(if phone { TEXT_TOUCH } else { TEXT_SM }).color(c.foreground))
                    .on_press(move |s: &mut State| s.automation_add(kind)),
            );
        }
    }
    out
}

/// The search band (`PopoverSearchBand`): a 40 px band with a hairline below.
fn search(t: &Tokens, ed: &EditorUi) -> El {
    let c = &t.colors;
    let field = text_input(&ed.add_query, if ui::pointer::coarse() { TEXT_BASE } else { TEXT_SM })
        .single_line()
        .align_y(rune::Align::Center)
        .key("automation-add-search")
        .label("Search steps")
        .placeholder("Search steps".to_owned(), c.muted_foreground)
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .on_submit(|s: &mut State, _tx: &mut rune::Tx| s.automation_add_top())
        // The popover closes on Escape from its search too.
        .on_input_key(|s: &mut State, key: &rune::KeyEvent, _tx: &mut rune::Tx| {
            if key.key != rune::Key::Escape {
                return false;
            }
            s.automation_close_add();
            true
        })
        .on_edit_menu(search_lens);
    row()
        .w_full()
        .h(BAND_H)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(
            icon(glyph("Search"), 13.0)
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
        .child(field)
}

pub(crate) fn add_menu(s: &State, t: &Tokens, ed: &EditorUi) -> Option<El> {
    let request = ed.adding.as_ref()?;
    let c = &t.colors;
    let groups = s.automation_add_groups();
    let mut list = col().w_full().padding(4.0);
    if groups.is_empty() {
        list = list.child(
            text("No step matches.")
                .key("automation-add-empty")
                .font(TEXT_XS)
                .color(c.muted_foreground)
                .px(8.0)
                .py(12.0),
        );
    }
    list = list.children(rows(t, &groups, request.phone));
    let menu = col()
        .key("automation-add-menu")
        .role("menu")
        .label("Add a step")
        .float_fill(t, c.popover)
        .border(1.0, c.border);
    if request.phone {
        let sheet = menu
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .max_h(480.0)
            .radius(16.0)
            .px(12.0)
            .pb(12.0)
            .gap(8.0)
            .child(
                text("Add a step")
                    .font(TITLE)
                    .color(c.foreground)
                    .role("heading")
                    .py(12.0),
            )
            .child(
                el().w_full()
                    .radius(12.0)
                    .fill(c.background)
                    .child(search(t, ed)),
            )
            .child(
                el().w_full()
                    .h(list_height(&groups, true).min(LIST_MAX_H))
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(list),
            );
        return Some(ui::paint::shadows(sheet, &t.shadows.elevation_lg));
    }
    let [w, h] = ed.flow.size;
    let list_h = list_height(&groups, false);
    let menu_h = BAND_H + list_h + 2.0;
    let menu = menu.w(MENU_W).radius(12.0).child(search(t, ed)).child(
        el().w_full()
            .h(list_h)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(list),
    );
    let menu = match request.anchor {
        // Below the "+", flipped above it and shifted inside when the canvas has no room.
        Some([x, y]) => {
            // Radix measures room against the window, so the menu may overhang the dock.
            let top = if y + GAP + menu_h <= h + DOCK_H - EDGE {
                y + GAP
            } else {
                (y - GAP - menu_h).max(EDGE)
            };
            menu.pin(
                Some(x.min(w - MENU_W - EDGE).max(EDGE)),
                Some(top),
                None,
                None,
            )
        }
        // Opened from the toolbar's "+": above it, its left edge on the button's.
        None => {
            let x = (w - TOOLBAR_W) / 2.0 + PLUS_LEFT;
            menu.pin(Some(x.max(EDGE)), None, None, Some(TOOLBAR_TOP - 1.0))
        }
    };
    Some(ui::paint::shadows(menu, &t.shadows.elevation_md))
}
