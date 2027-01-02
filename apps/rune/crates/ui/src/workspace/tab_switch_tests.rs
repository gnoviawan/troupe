//! A tab switch swaps the pane's body whole (no cross-fade, B3 of the December 2026 UI audit),
//! the tab close button is a 24 pt target, and the pane around the tabs is no control: with the
//! app's pointing hand on pressables, only the tabs show it.
use model::Ids;
use model::persistence::hydrate;
use rune::{Cursor, Cx, El, Env, Runtime, col, text};
use serde_json::{Value, json};

use super::*;
use crate::overlay;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

struct S {
    ws: Workspace,
}

fn lens(s: &mut S) -> &mut Workspace {
    &mut s.ws
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    // The app's root turns the hand on for every pressable (`app/src/view.rs`).
    cx.press_cursor(Cursor::Pointer);
    let t = theme::tokens("termul", true);
    let mut layer = Vec::new();
    let empty = || text("empty");
    let body = super::view(
        &s.ws,
        lens,
        t,
        cx,
        Slots {
            leading: Vec::new(),
            empty: &empty,
            launcher: &|| text("launcher"),
            new_tab: NewTab::default(),
            // A body that holds a keyed child, so a test sees what the body carries in.
            tab: &|tab| {
                Some(
                    col()
                        .key(format!("tab-body-{}", tab.id()))
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .child(text(format!("inner {}", tab.id())).key(format!("inner-{}", tab.id()))),
                )
            },
            title: &|_| None,
            badge: &|_| 0,
            glyph: &|_| None,
            chat_tab: &|_| super::ChatTab::default(),
            browser_tab: &|_| super::BrowserTab::default(),
            editor_busy: &|_| false,
            editor_slot: &|_| crate::editor::EditorSlot::Idle,
            terminal_closing: &|_| false,
            reload_blocked: &|_| None,
            can_fork: &|_| false,
            pop_out: false,
            dark: true,
            caption: 0.0,
        },
        &mut layer,
    );
    overlay::root(body, layer)
}

fn path(n: usize) -> String {
    format!("/p/f{n}.md")
}

fn file(n: usize) -> Value {
    json!({
        "filePath": path(n), "cursorPosition": { "line": 1, "col": 1 }, "scrollTop": 0.0,
        "viewMode": "code", "isDirty": false, "lastModified": 1000.0
    })
}

/// One pane with three editor tabs, the first active; `still` is Reduce Motion.
fn pane(still: bool) -> Runtime<S> {
    let tabs: Vec<Value> = (0..3).map(|n| json!({ "type": "editor", "filePath": path(n) })).collect();
    let first = format!("edit-{}", path(0));
    let record = json!({
        "_version": 1,
        "data": {
            "openFiles": (0..3).map(file).collect::<Vec<_>>(),
            "activeFilePath": path(0),
            "expandedDirs": [],
            "activeTabId": first,
            "paneLayout": { "type": "leaf", "id": "left", "tabs": tabs, "activeTabId": first },
            "activePaneId": "left"
        }
    });
    let mut ws = Workspace::new(Box::new(Counter(0)));
    let hydrated = hydrate(Some(record), Some("/p"), &[], None, ws.ids(), &mut Vec::new());
    ws.activate("p", Some(hydrated));
    let mut rt = Runtime::new(S { ws }, view, (1000.0, 700.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(still);
    for _ in 0..3 {
        rt.frame(0.016);
    }
    rt
}

/// Every element keyed `key`, exiting ones included.
fn all(rt: &Runtime<S>, key: &str) -> Vec<rune::ElementInfo> {
    rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(key)).collect()
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    all(rt, key).into_iter().find(|e| !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

fn click(rt: &mut Runtime<S>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn body(n: usize) -> String {
    format!("tab-body-edit-{}", path(n))
}

fn inner(n: usize) -> String {
    format!("inner-edit-{}", path(n))
}

fn tab(n: usize) -> String {
    format!("tab-edit-{}", path(n))
}

fn switch_lands_at_once(still: bool) {
    let mut rt = pane(still);
    assert_eq!(all(&rt, &body(0)).len(), 1, "the first tab's body shows");
    let [x, y, w, h] = rect(&rt, &tab(1));
    click(&mut rt, x + w / 2.0, y + h / 2.0);
    // Sample the frames a 0.3 s fade would span.
    for frame in 0..20 {
        rt.frame(0.016 * (frame + 4) as f64);
        let shown = all(&rt, &body(1));
        assert_eq!(shown.len(), 1, "frame {frame}: the second tab's body is mounted once");
        assert_eq!(shown[0].opacity, 1.0, "frame {frame}: it shows whole, no fade in");
        assert!(all(&rt, &body(0)).is_empty(), "frame {frame}: the first tab's body left at once, no fade out");
        // What the bodies hold lands with them: no default presence fade inside either.
        assert!(all(&rt, &inner(0)).is_empty(), "frame {frame}: nothing of the first body lingers");
        let held = all(&rt, &inner(1));
        assert_eq!(held.len(), 1, "frame {frame}: the second body's child is mounted once");
        assert_eq!(held[0].opacity, 1.0, "frame {frame}: the second body's child shows whole");
    }
}

#[test]
fn a_tab_switch_swaps_the_body_whole_with_no_cross_fade() {
    switch_lands_at_once(false);
}

#[test]
fn a_tab_switch_under_reduced_motion_swaps_the_body_whole_too() {
    switch_lands_at_once(true);
}

#[test]
fn the_tab_close_button_is_a_24pt_target_and_its_edge_closes_the_tab() {
    let mut rt = pane(false);
    let close = format!("tab-close-edit-{}", path(0));
    let [x, y, w, h] = rect(&rt, &close);
    assert_eq!((w, h), (24.0, 24.0), "the hit area is the whole close slot");
    let tab_h = rect(&rt, &tab(0))[3];
    assert!(h <= tab_h, "it fits inside the 32 pt tab: {h} vs {tab_h}");
    // 2 pt in from the corner: outside the old 16 pt square, inside the new one.
    click(&mut rt, x + 2.0, y + 2.0);
    for _ in 0..3 {
        rt.frame(0.016);
    }
    assert!(all(&rt, &tab(0)).iter().all(|e| e.exiting), "a press at the target's edge closes the tab");
    let leaf = model::workspace::find_leaf(&rt.state.ws.tree().root, "left").expect("the pane");
    assert_eq!(leaf.tabs.len(), 2, "two tabs are left");
}

#[test]
fn the_pane_body_shows_the_arrow_and_only_its_tabs_the_hand() {
    let mut rt = pane(false);
    let [x, y, w, h] = rect(&rt, &body(0));
    rt.pointer_move(x + w / 2.0, y + h / 2.0 + 60.0);
    rt.frame(0.1);
    assert_eq!(rt.cursor(), Cursor::Default, "a press on the pane only focuses it: no hand");
    let [x, y, w, h] = rect(&rt, &tab(1));
    rt.pointer_move(x + w / 3.0, y + h / 2.0);
    rt.frame(0.2);
    assert_eq!(rt.cursor(), Cursor::Pointer, "a tab is a control");
}

/// A page that asks for its own width, as a chat does: the commit that opens it builds it again
/// once that is known.
fn asking(page: &usize, cx: &mut Cx<usize>) -> El {
    let key = format!("page-{page}");
    let width = cx.layout_size(&key).map_or(0.0, |[w, _]| w);
    let root = col().key("pages").w_full().h_full();
    let root = if super::swapped("asking", key.clone()) { root.instant_changes() } else { root };
    root.child(col().key(key).w_full().h(40.0).child(text(format!("{width} wide"))))
}

#[test]
fn a_page_built_twice_in_one_commit_still_lands_at_once() {
    let mut rt = Runtime::new(0, asking, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.016);
    rt.update(|page, _| *page = 1);
    rt.frame(0.016);
    let elements = rt.elements();
    let page = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key));
    assert_eq!(page("page-1").expect("the new page").opacity, 1.0, "no fade in");
    assert!(page("page-0").is_none(), "no fade out");
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("400 wide")), "it was built again with its width");
}
