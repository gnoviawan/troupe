use model::Ids;
use model::persistence::hydrate;
use rune::{Cx, El, Env, Mods, PointerButton, Runtime, WheelEvent, text};
use serde_json::{Value, json};

use super::tab_scroll::wheel_target;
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
            tab: &|_| None,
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

/// The file whose name is wider than a tab.
const LONG: usize = 99;

fn path(n: usize) -> String {
    if n == LONG {
        return "/p/stop-duplicate-orders-at-checkout-before-the-release.md".into();
    }
    format!("/p/f{n}.md")
}

fn file(n: usize) -> Value {
    json!({
        "filePath": path(n), "cursorPosition": { "line": 1, "col": 1 }, "scrollTop": 0.0,
        "viewMode": "code", "isDirty": false, "lastModified": 1000.0
    })
}

/// One pane with `count` editor tabs in a 1000 pt window, the first one active. Fourteen
/// 100 pt tabs overflow the bar.
fn pane(count: usize) -> Runtime<S> {
    pane_of(0..count)
}

fn pane_of(files: std::ops::Range<usize>) -> Runtime<S> {
    let opened = path(files.start);
    let tabs: Vec<Value> = files.clone().map(|n| json!({ "type": "editor", "filePath": path(n) })).collect();
    let first = format!("edit-{opened}");
    let record = json!({
        "_version": 1,
        "data": {
            "openFiles": files.map(file).collect::<Vec<_>>(),
            "activeFilePath": opened,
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
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..3 {
        rt.frame(0.016);
    }
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

fn tab(n: usize) -> String {
    format!("tab-edit-{}", path(n))
}

/// A point on the first tab, where the wheel turns.
fn over_tabs(rt: &Runtime<S>) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, &tab(0));
    (x + w / 2.0, y + h / 2.0)
}

#[test]
fn a_plain_wheel_over_overflowing_tabs_scrolls_them_sideways() {
    let mut rt = pane(14);
    let (x, y) = over_tabs(&rt);
    let before = rect(&rt, &tab(0))[0];
    // The wheel turned down: content moves up, which the strip takes as moving left.
    rt.wheel_xy(x, y, 0.0, -120.0);
    settle(&mut rt);
    let after = rect(&rt, &tab(0))[0];
    assert!((before - after - 120.0).abs() < 1.0, "first tab moved from {before} to {after}");

    rt.wheel_xy(x, y, 0.0, 120.0);
    settle(&mut rt);
    assert!((rect(&rt, &tab(0))[0] - before).abs() < 1.0, "wheel up scrolls back to the start");
}

#[test]
fn wheel_deltas_before_a_frame_add_up() {
    let mut rt = pane(14);
    let (x, y) = over_tabs(&rt);
    let before = rect(&rt, &tab(0))[0];
    rt.wheel_xy(x, y, 0.0, -60.0);
    rt.wheel_xy(x, y, 0.0, -60.0);
    settle(&mut rt);
    let after = rect(&rt, &tab(0))[0];
    assert!((before - after - 120.0).abs() < 1.0, "first tab moved from {before} to {after}");
}

#[test]
fn the_wheel_stops_at_the_last_tab() {
    let mut rt = pane(14);
    let (x, y) = over_tabs(&rt);
    rt.wheel_xy(x, y, 0.0, -10_000.0);
    settle(&mut rt);
    let last = rect(&rt, &tab(13));
    let bar = rect(&rt, "tab-scroll-left");
    // The list's trailing 4 pt padding sits between the last tab and the viewport's end.
    assert!((last[0] + last[2] + 4.0 - (bar[0] + bar[2])).abs() < 1.0, "last tab {last:?} ends the strip {bar:?}");
}

#[test]
fn wheel_target_leaves_horizontal_modified_and_fitting_wheels_alone() {
    assert_eq!(wheel_target(0.0, 0.0, &WheelEvent::new(0.0, -40.0)), None, "nothing to scroll");
    assert_eq!(wheel_target(0.0, 500.0, &WheelEvent::new(-40.0, 0.0)), None, "Rune scrolls a sideways delta");
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    assert_eq!(wheel_target(0.0, 500.0, &WheelEvent::new(0.0, -40.0).mods(ctrl)), None, "Ctrl + wheel zooms");
    assert_eq!(wheel_target(490.0, 500.0, &WheelEvent::new(0.0, -40.0)), Some(500.0));
}

#[test]
fn activating_an_offscreen_tab_reveals_it_clear_of_the_edge_fade() {
    let mut rt = pane(14);
    let active = format!("edit-{}", path(10));
    rt.update(|s, tx| {
        s.ws.select("left", &active);
        s.ws.reveal_active_tabs(tx);
    });
    settle(&mut rt);
    let shown = rect(&rt, &tab(10));
    let bar = rect(&rt, "tab-scroll-left");
    let clear_right = bar[0] + bar[2] - (shown[0] + shown[2]);
    assert!((clear_right - 32.0).abs() < 1.0, "tab stops clear of the right fade: {shown:?} in {bar:?}");

    let active = format!("edit-{}", path(2));
    rt.update(|s, tx| {
        s.ws.select("left", &active);
        s.ws.reveal_active_tabs(tx);
    });
    settle(&mut rt);
    let shown = rect(&rt, &tab(2));
    let clear_left = shown[0] - bar[0];
    assert!((clear_left - 32.0).abs() < 1.0, "tab stops clear of the left fade: {shown:?} in {bar:?}");
}

#[test]
fn a_revealed_active_tab_is_not_chased_after_the_user_scrolls_away() {
    let mut rt = pane(14);
    let active = format!("edit-{}", path(10));
    rt.update(|s, tx| {
        s.ws.select("left", &active);
        s.ws.reveal_active_tabs(tx);
    });
    settle(&mut rt);
    let revealed = rect(&rt, &tab(10))[0];

    let bar = rect(&rt, "tab-scroll-left");
    rt.wheel_xy(bar[0] + bar[2] / 2.0, bar[1] + bar[3] / 2.0, 0.0, 120.0);
    rt.update(|s, tx| s.ws.reveal_active_tabs(tx));
    settle(&mut rt);
    assert!(rect(&rt, &tab(10))[0] > revealed + 100.0, "the user's scroll back wins over the one reveal");
}

#[test]
fn a_middle_click_closes_the_tab() {
    let mut rt = pane(3);
    let [x, y, w, h] = rect(&rt, &tab(1));
    let (x, y) = (x + w / 3.0, y + h / 2.0);
    rt.button_down(x, y, PointerButton::Middle);
    rt.button_up(x, y, PointerButton::Middle);
    settle(&mut rt);
    let ids: Vec<String> = model::workspace::leaves(rt.state.ws.root()).iter().flat_map(|l| l.tabs.iter().map(|t| t.id().to_owned())).collect();
    assert_eq!(ids, vec![format!("edit-{}", path(0)), format!("edit-{}", path(2))]);
}

#[test]
fn closing_a_duplicate_tab_in_the_second_pane_keeps_the_first_pane_and_buffer() {
    let dup = path(0);
    let other = path(1);
    let dup_tab = format!("edit-{dup}");
    let other_tab = format!("edit-{other}");
    let record = json!({
        "_version": 1,
        "data": {
            "openFiles": [file(0), file(1)],
            "activeFilePath": dup,
            "expandedDirs": [],
            "activeTabId": dup_tab,
            "paneLayout": {
                "type": "split",
                "id": "split-1",
                "direction": "horizontal",
                "sizes": [50.0, 50.0],
                "children": [
                    {
                        "type": "leaf",
                        "id": "left",
                        "tabs": [{ "type": "editor", "filePath": dup }],
                        "activeTabId": dup_tab
                    },
                    {
                        "type": "leaf",
                        "id": "right",
                        "tabs": [
                            { "type": "editor", "filePath": dup },
                            { "type": "editor", "filePath": other }
                        ],
                        "activeTabId": dup_tab
                    }
                ]
            },
            "activePaneId": "right"
        }
    });
    let mut ws = Workspace::new(Box::new(Counter(0)));
    let hydrated = hydrate(Some(record), Some("/p"), &[], None, ws.ids(), &mut Vec::new());
    ws.activate("p", Some(hydrated));
    let mut rt = Runtime::new(S { ws }, view, (1000.0, 700.0), Env::new(true, 1.0));
    settle(&mut rt);

    let right_close = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(format!("tab-close-{dup_tab}").as_str()) && !e.exiting && e.rect[0] >= 500.0)
        .expect("right pane close button");
    let (cx, cy) = (right_close.rect[0] + right_close.rect[2] / 2.0, right_close.rect[1] + right_close.rect[3] / 2.0);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);

    let panes = model::workspace::leaves(rt.state.ws.root());
    assert_eq!(panes.len(), 2);
    assert_eq!(panes[0].id, "left");
    assert_eq!(panes[0].tabs.iter().map(|t| t.id()).collect::<Vec<_>>(), vec![dup_tab.as_str()]);
    assert_eq!(panes[1].id, "right");
    assert_eq!(panes[1].tabs.iter().map(|t| t.id()).collect::<Vec<_>>(), vec![other_tab.as_str()]);
    assert!(rt.state.ws.files.get(&dup).is_some(), "shared file buffer stays open for left pane");

    rt.update(|s, _| {
        s.ws.step(model::workspace::Event::AddEditorTab(dup.clone(), Some("right".to_owned())));
        s.ws.close_many_in_pane("right", vec![dup_tab.clone()]);
    });
    let panes = model::workspace::leaves(rt.state.ws.root());
    assert_eq!(panes[0].tabs.iter().map(|t| t.id()).collect::<Vec<_>>(), vec![dup_tab.as_str()]);
    assert_eq!(panes[1].tabs.iter().map(|t| t.id()).collect::<Vec<_>>(), vec![other_tab.as_str()]);
    assert!(rt.state.ws.files.get(&dup).is_some(), "bulk close in right pane keeps shared file buffer for left pane");

    rt.update(|s, _| {
        s.ws.step(model::workspace::Event::AddEditorTab(dup.clone(), Some("right".to_owned())));
        s.ws.confirm_close = Some(dup.clone());
        s.ws.confirm_close_pane = Some("right".to_owned());
        s.ws.save_and_close();
        // Tab leaves right pane before save completes while left pane still holds it.
        s.ws.step(model::workspace::Event::CloseTab("right".to_owned(), dup_tab.clone()));
        s.ws.saved(&dup);
    });
    assert!(rt.state.ws.files.get(&dup).is_some(), "save completion after right pane lost tab keeps file record for left pane");
}

#[test]
fn a_long_title_never_squeezes_the_tabs_icon() {
    let rt = pane_of(LONG..LONG + 1);
    assert_eq!(rect(&rt, &tab(LONG))[2], 200.0, "the title is cut at the widest tab");
    let glyph = rect(&rt, &format!("tab-glyph-edit-{}", path(LONG)));
    assert_eq!([glyph[2], glyph[3]], [14.0, 14.0]);
}
