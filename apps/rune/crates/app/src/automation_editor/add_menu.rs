//! The add menu (`AddNodeMenu.tsx`): "Search steps" over the kinds by group, "No step
//! matches." when the search leaves none, Enter takes the top match. Desktop opens a 240 px
//! menu at the "+" that asked (above the toolbar's "+"); the phone opens a bottom sheet titled
//! "Add a step".

use model::automations::NodeKind;
use model::automations::kinds::{self, Group};
use rune::{El, col, el, icon, row, text, text_input};
use theme::Tokens;
use ui::automations::{glyph, kind_icon};
use ui::type_::{TEXT_SM, TEXT_XS, sans};

use crate::State;
use crate::automation_editor::EditorUi;

/// `w-60`.
const MENU_W: f32 = 240.0;
/// `max-h-80` of rows under the 40 px search band, in a 4 px shell.
const MENU_MAX_H: f32 = 40.0 + 320.0 + 8.0;
/// Radix's `sideOffset` and collision padding.
const GAP: f32 = 4.0;
const EDGE: f32 = 8.0;
/// The editor toolbar's width on a desktop: nine 28 px buttons in four groups (`FlowToolbar`).
const TOOLBAR_W: f32 = 9.0 * 28.0 + 5.0 * 2.0 + 3.0 * 5.0 + 8.0 + 2.0;
/// The toolbar's "+" top-left, from its own top-left.
const PLUS_AT: [f32; 2] = [5.0, 5.0];
/// From the stage's bottom to the toolbar's top (`bottom-3`, 28 px buttons in a 4 px shell).
const TOOLBAR_TOP: f32 = 12.0 + 28.0 + 8.0 + 2.0;

fn search_lens(s: &mut State) -> &mut rune::TextEdit {
    &mut s
        .automations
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
                .font(sans(12.0, 500.0, 16.8))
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
                    .min_h(if phone { 44.0 } else { 32.0 })
                    .px(8.0)
                    .py(6.0)
                    .gap(8.0)
                    .radius(8.0)
                    .items_center()
                    .hover(c.foreground.alpha(0.06))
                    .child(
                        icon(kind_icon(kind), if phone { 18.0 } else { 16.0 })
                            .color(c.muted_foreground),
                    )
                    .child(text(kinds::label(kind)).font(TEXT_SM).color(c.foreground))
                    .on_press(move |s: &mut State| s.automation_add(kind)),
            );
        }
    }
    out
}

/// The search band (`PopoverSearchBand`): a 40 px band with a hairline below.
fn search(t: &Tokens, ed: &EditorUi) -> El {
    let c = &t.colors;
    let field = text_input(&ed.add_query, TEXT_SM)
        .single_line()
        .key("automation-add-search")
        .label("Search steps")
        .placeholder("Search steps".to_owned(), c.muted_foreground)
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .autofocus()
        .on_submit(|s: &mut State, _tx: &mut rune::Tx| s.automation_add_top())
        .on_edit(search_lens);
    row()
        .w_full()
        .h(40.0)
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
        .fill(c.popover)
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
                    .font(sans(16.0, 600.0, 24.0))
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
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(list),
            );
        return Some(ui::paint::shadows(sheet, &t.shadows.elevation_lg));
    }
    let [w, h] = ed.flow.size;
    let (left, top) = match request.anchor {
        // Below the "+", flipped above it and shifted inside when the canvas has no room.
        Some([x, y]) => {
            let top = if y + GAP + MENU_MAX_H <= h - EDGE {
                y + GAP
            } else {
                (y - GAP - MENU_MAX_H).max(EDGE)
            };
            (x.min(w - MENU_W - EDGE).max(EDGE), top)
        }
        None => {
            let x = (w - TOOLBAR_W) / 2.0 + PLUS_AT[0];
            let y = h - TOOLBAR_TOP + PLUS_AT[1];
            (x.max(EDGE), (y - GAP - MENU_MAX_H).max(EDGE))
        }
    };
    let menu = menu
        .pin(Some(left), Some(top), None, None)
        .w(MENU_W)
        .max_h(MENU_MAX_H)
        .radius(12.0)
        .child(search(t, ed))
        .child(
            el().w_full()
                .grow(1.0)
                .min_h(0.0)
                .max_h(320.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        );
    Some(ui::paint::shadows(menu, &t.shadows.elevation_md))
}
