//! The outline's depth menu (`OutlineDepthMenu`): "Show headings down to" with an H1 to H6
//! track, then Collapse all and Expand all when they apply, and Hide outline. Picking a level
//! keeps the menu open, as the React track's plain buttons do; the rows close it.

use model::editor::outline;
use rune::{El, row, text};
use theme::Tokens;

use super::Editors;
use super::view::{Get, Lens};
use crate::overlay::{Menu, MenuItem, Placement};
use crate::type_::sans;

const LEVELS: [u8; 6] = [1, 2, 3, 4, 5, 6];

/// The menu's key: its surface is `toc-depth-menu-{path}-menu`.
fn menu_key(path: &str) -> String {
    format!("toc-depth-menu-{path}")
}

/// The H1 to H6 track (`role="radiogroup"`): the depth is the active segment; shallower levels
/// read muted, deeper ones fainter still.
fn track<S: 'static>(t: &Tokens, lens: Lens<S>, path: &str, depth: u8) -> El {
    let c = &t.colors;
    let mut track = row()
        .key(format!("toc-depth-track-{path}"))
        .role("radiogroup")
        .label("Show headings down to")
        .h(28.0)
        .mx(4.0)
        .mb(4.0)
        .gap(2.0)
        .padding(2.0)
        .items_center()
        .radius(8.0)
        .fill(c.background)
        .border(1.0, c.border);
    for level in LEVELS {
        let active = level == depth;
        let ink = if active {
            c.foreground
        } else if level < depth {
            c.muted_foreground
        } else {
            c.muted_foreground.alpha(0.6)
        };
        let mut seg = row()
            .key(format!("toc-depth-{path}-h{level}"))
            .role("radio")
            .label(format!("H{level}"))
            .checked(active)
            .h(24.0)
            .grow(1.0)
            .center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06))
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .on_press(move |s: &mut S| lens(s).set_toc_depth(level))
            .child(text(format!("H{level}")).font(sans(12.0, 500.0, 16.0)).color(ink));
        if active {
            seg = seg.fill(c.foreground.alpha(0.1));
        }
        track = track.child(seg);
    }
    track
}

/// Mounts the open outline depth menu in `layer`, below the end of its trigger.
pub fn layer<S: 'static>(s: &S, get: Get<S>, lens: Lens<S>, t: &'static Tokens, layer: &mut Vec<El>) {
    let editors: &Editors = get(s);
    let Some(path) = editors.toc_menu.as_deref() else {
        return;
    };
    let (Some(doc), Some(pane)) = (editors.docs.docs.get(path), editors.panes.get(path)) else {
        return;
    };
    if !editors.toc.open || !pane.markdown {
        return;
    }
    let c = &t.colors;
    let depth = editors.toc.depth;
    let parents = outline::parent_keys(&super::outline::all_headings(doc), depth);
    let collapsed = parents.iter().filter(|k| pane.toc.collapsed.contains(*k)).count();
    let caption = row()
        .key(format!("toc-depth-caption-{path}"))
        .px(8.0)
        .pt(6.0)
        .pb(6.0)
        .child(text("Show headings down to").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    let mut menu = Menu::new(menu_key(path))
        .name("Outline depth")
        .width(224.0)
        .placement(Placement::BottomEnd)
        .open(true)
        .on_close(move |s: &mut S| lens(s).close_toc_menu())
        .custom(caption)
        .custom(track(t, lens, path, depth))
        .separator();
    if collapsed < parents.len() {
        let p = path.to_owned();
        menu = menu.item(MenuItem::new("Collapse all").icon(&theme::icons::CHEVRONS_DOWN_UP).on_select(move |s: &mut S| {
            let editors = lens(s);
            editors.set_toc_collapsed(&p, parents.clone());
            editors.close_toc_menu();
        }));
    }
    if collapsed > 0 {
        let p = path.to_owned();
        menu = menu.item(MenuItem::new("Expand all").icon(&theme::icons::CHEVRON_DOWN).on_select(move |s: &mut S| {
            let editors = lens(s);
            editors.set_toc_collapsed(&p, Vec::new());
            editors.close_toc_menu();
        }));
    }
    let p = path.to_owned();
    menu = menu.item(MenuItem::new("Hide outline").icon(&theme::icons::PANEL_RIGHT).on_select(move |s: &mut S| {
        let editors = lens(s);
        editors.close_toc_menu();
        editors.toggle_toc(&p);
    }));
    menu.overlay(t, layer, &super::outline::depth_key(path));
}

#[cfg(test)]
#[path = "outline_menu_tests.rs"]
mod tests;
