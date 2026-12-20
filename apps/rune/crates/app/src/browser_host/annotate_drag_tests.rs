//! The pane draws a box tool's drag itself while still forwarding it to the page,
//! and replies the view cannot show do not rebuild it.

use client::link::Status;
use client::ws::{Command, Output};
use model::browser::AnnotateTool;
use rune::Runtime;
use serde_json::{Value, json};

use super::controls_tests::{live_tab, push_view};
use crate::State;

fn pointer(action: &str, x: f64, y: f64) -> Value {
    json!({
        "kind": "pointer",
        "action": action,
        "x": x,
        "y": y,
        "button": "left",
        "buttons": if action == "up" { 0 } else { 1 },
        "clickCount": 1,
        "modifiers": 0,
    })
}

fn last_call(s: &State, kind: &str) -> u64 {
    s.session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::RawCall { call, kind: k, .. } if k == kind => Some(*call),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {kind} sent"))
}

/// Each `browser_tab_input` sent, oldest first, as `"action@x,y"`.
fn forwarded(s: &State) -> Vec<String> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { kind, payload, .. } if kind == "browser_tab_input" => {
                let e = &payload["event"];
                Some(format!("{}@{},{}", e["action"].as_str()?, e["x"], e["y"]))
            }
            _ => None,
        })
        .collect()
}

/// A live tab in annotate mode with `tool`, its overlay injected.
fn annotating(tool: AnnotateTool) -> (State, String) {
    let (mut s, tab) = live_tab();
    s.browser_enter_annotate(&tab, tool, false);
    let inject = last_call(&s, "browser_tab_annotation_inject");
    s.apply(Output::Reply {
        call: inject,
        result: Ok(Some(json!({}))),
    });
    s.session.sync.sent.clear();
    (s, tab)
}

fn drag_rect(s: &State, tab: &str) -> Option<[f32; 4]> {
    let rt = &s.browser.panes[tab];
    rt.annotate_drag.map(|drag| {
        assert_eq!(
            drag.rect(),
            rt.drag_box.rect(),
            "the drawn box matches the drag"
        );
        drag.rect()
    })
}

#[test]
fn a_rectangle_drag_draws_its_box_and_still_reaches_the_page() {
    let (mut s, tab) = annotating(AnnotateTool::Rectangle);
    s.browser_send_input(&tab, pointer("down", 10.0, 20.0));
    s.browser_send_input(&tab, pointer("move", 110.0, 70.0));
    assert_eq!(drag_rect(&s, &tab), Some([10.0, 20.0, 100.0, 50.0]));
    assert_eq!(forwarded(&s), ["down@10.0,20.0", "move@110.0,70.0"]);

    s.browser_send_input(&tab, pointer("up", 110.0, 70.0));
    assert_eq!(drag_rect(&s, &tab), None);
    assert_eq!(
        forwarded(&s),
        ["down@10.0,20.0", "move@110.0,70.0", "up@110.0,70.0"]
    );
}

#[test]
fn a_drag_up_and_to_the_left_has_a_positive_size() {
    let (mut s, tab) = annotating(AnnotateTool::ScreenshotArea);
    s.browser_send_input(&tab, pointer("down", 200.0, 150.0));
    s.browser_send_input(&tab, pointer("move", 120.0, 90.0));
    assert_eq!(drag_rect(&s, &tab), Some([120.0, 90.0, 80.0, 60.0]));
}

#[test]
fn the_box_follows_the_newest_move_while_one_is_in_flight() {
    let (mut s, tab) = annotating(AnnotateTool::Rectangle);
    s.browser_send_input(&tab, pointer("down", 10.0, 20.0));
    for x in [30.0, 50.0, 70.0] {
        s.browser_send_input(&tab, pointer("move", x, 40.0));
    }
    assert_eq!(drag_rect(&s, &tab), Some([10.0, 20.0, 60.0, 20.0]));
    assert_eq!(
        forwarded(&s),
        ["down@10.0,20.0", "move@30.0,40.0"],
        "the page gets moves one at a time"
    );
}

#[test]
fn comment_and_ruler_drags_draw_no_box() {
    for tool in [AnnotateTool::Comment, AnnotateTool::Ruler] {
        let (mut s, tab) = annotating(tool);
        s.browser_send_input(&tab, pointer("down", 10.0, 20.0));
        s.browser_send_input(&tab, pointer("move", 110.0, 70.0));
        assert_eq!(drag_rect(&s, &tab), None, "{tool:?}");
        assert_eq!(forwarded(&s), ["down@10.0,20.0", "move@110.0,70.0"]);
    }
}

/// The commands sent to the page overlay, oldest first.
fn overlay_commands(s: &State) -> Vec<Value> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall { kind, payload, .. } if kind == "browser_tab_annotation_cmd" => {
                Some(payload["command"].clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_overlay_leaves_its_drag_box_to_the_pane_once_injected() {
    let (mut s, tab) = live_tab();
    s.browser_enter_annotate(&tab, AnnotateTool::Rectangle, false);
    let inject = last_call(&s, "browser_tab_annotation_inject");
    s.apply(Output::Reply {
        call: inject,
        result: Ok(Some(json!({}))),
    });
    assert_eq!(
        overlay_commands(&s),
        [
            json!({ "type": "set_host_drag_box", "on": true }),
            json!({ "type": "set_pins_hidden", "hidden": false }),
            json!({ "type": "set_active", "active": true }),
            json!({ "type": "set_tool", "tool": "rectangle" }),
        ]
    );
}

#[test]
fn a_reinjected_overlay_keeps_the_pins_hidden() {
    let (mut s, tab) = annotating(AnnotateTool::Rectangle);
    s.browser_toggle_pins_hidden(&tab);
    push_view(
        &mut s,
        json!({ "tabId": "host-tab-1", "url": "http://127.0.0.1:8199/next", "title": "Next",
                "loading": true, "agentControlled": false, "epoch": 2 }),
    );
    push_view(
        &mut s,
        json!({ "tabId": "host-tab-1", "url": "http://127.0.0.1:8199/next", "title": "Next",
                "loading": false, "agentControlled": false, "epoch": 2 }),
    );
    let inject = last_call(&s, "browser_tab_annotation_inject");
    s.session.sync.sent.clear();
    s.apply(Output::Reply {
        call: inject,
        result: Ok(Some(json!({}))),
    });
    assert_eq!(
        overlay_commands(&s),
        [
            json!({ "type": "set_host_drag_box", "on": true }),
            json!({ "type": "set_pins_hidden", "hidden": true }),
            json!({ "type": "set_active", "active": true }),
            json!({ "type": "set_tool", "tool": "rectangle" }),
        ]
    );
}

#[test]
fn a_second_injection_reply_keeps_a_drag_started_after_the_first() {
    let (mut s, tab) = live_tab();
    s.browser_enter_annotate(&tab, AnnotateTool::Rectangle, false);
    let first = last_call(&s, "browser_tab_annotation_inject");
    s.browser_enter_annotate(&tab, AnnotateTool::Rectangle, false);
    let second = last_call(&s, "browser_tab_annotation_inject");
    assert_ne!(first, second, "two injection requests are outstanding");
    s.apply(Output::Reply {
        call: first,
        result: Ok(Some(json!({}))),
    });

    s.browser_send_input(&tab, pointer("down", 10.0, 20.0));
    s.browser_send_input(&tab, pointer("move", 110.0, 70.0));
    s.session.sync.sent.clear();
    s.apply(Output::Reply {
        call: second,
        result: Ok(Some(json!({}))),
    });
    assert_eq!(
        overlay_commands(&s),
        Vec::<Value>::new(),
        "no set_tool clears the page's drag"
    );
    assert_eq!(drag_rect(&s, &tab), Some([10.0, 20.0, 100.0, 50.0]));
}

#[test]
fn an_injection_reply_that_resets_the_tool_drops_a_drag_made_before_it() {
    let (mut s, tab) = live_tab();
    s.browser_enter_annotate(&tab, AnnotateTool::Rectangle, false);
    let inject = last_call(&s, "browser_tab_annotation_inject");
    s.browser_send_input(&tab, pointer("down", 10.0, 20.0));
    s.browser_send_input(&tab, pointer("move", 110.0, 70.0));
    assert_eq!(drag_rect(&s, &tab), Some([10.0, 20.0, 100.0, 50.0]));

    s.apply(Output::Reply {
        call: inject,
        result: Ok(Some(json!({}))),
    });
    assert_eq!(drag_rect(&s, &tab), None);
}

/// A rectangle drag held at (10,20)-(110,70).
fn dragging() -> (State, String) {
    let (mut s, tab) = annotating(AnnotateTool::Rectangle);
    s.browser_send_input(&tab, pointer("down", 10.0, 20.0));
    s.browser_send_input(&tab, pointer("move", 110.0, 70.0));
    assert_eq!(drag_rect(&s, &tab), Some([10.0, 20.0, 100.0, 50.0]));
    (s, tab)
}

#[test]
fn a_tool_change_mid_drag_drops_the_box_as_the_page_drops_its_drag() {
    let (mut s, tab) = dragging();
    s.browser_capture_area(&tab);
    assert_eq!(drag_rect(&s, &tab), None, "the area-screenshot shortcut");
    s.browser_send_input(&tab, pointer("move", 150.0, 90.0));
    assert_eq!(drag_rect(&s, &tab), None, "a later move does not revive it");

    let (mut s, tab) = dragging();
    s.browser_select_annotation_tool(&tab, AnnotateTool::ScreenshotArea);
    assert_eq!(drag_rect(&s, &tab), None, "the tool picker");
}

#[test]
fn leaving_annotate_mode_mid_drag_drops_the_box() {
    let (mut s, tab) = dragging();
    s.browser_exit_annotate(&tab);
    assert_eq!(drag_rect(&s, &tab), None);
}

#[test]
fn a_new_document_mid_drag_drops_the_box() {
    let (mut s, tab) = dragging();
    push_view(
        &mut s,
        json!({ "tabId": "host-tab-1", "url": "http://127.0.0.1:8199/next", "title": "Next",
                "loading": true, "agentControlled": false, "epoch": 2 }),
    );
    assert_eq!(drag_rect(&s, &tab), None);
}

#[test]
fn a_closed_page_mid_drag_drops_the_box() {
    let (mut s, tab) = dragging();
    s.apply(Output::WatchDelta {
        watch: troupe_protocol::ws::WsWatchName::BrowserScreencast,
        scope: "host-tab-1".into(),
        delta: json!({ "event": "tab_closed", "tabId": "host-tab-1" }),
    });
    assert_eq!(drag_rect(&s, &tab), None);
}

#[test]
fn a_failed_attach_mid_drag_drops_the_box() {
    let (mut s, tab) = dragging();
    s.apply(Output::Status(Status::Reconnecting {
        tries: 1,
        delay_s: 1.0,
    }));
    s.apply(Output::Status(Status::Live));
    let attach = last_call(&s, "browser_tab_attach");
    s.apply(Output::Reply {
        call: attach,
        result: Err(troupe_protocol::ws::WsError {
            code: "closed".into(),
            message: "gone".into(),
            details: None,
        }),
    });
    assert_eq!(drag_rect(&s, &tab), None);
}

fn render(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

#[test]
fn the_pane_draws_the_box_over_the_page_only_while_a_box_tool_drags() {
    let (mut s, tab) = annotating(AnnotateTool::Rectangle);
    s.browser_send_input(&tab, pointer("down", 10.0, 20.0));
    s.browser_send_input(&tab, pointer("move", 110.0, 70.0));
    let key = ui::browser::drag_box_key(&tab);
    let mut rt = render(s);
    let (surface, _) = rt
        .presented(&ui::browser::surface_key(&tab))
        .expect("page surface");
    let (drawn, _) = rt.presented(&key).expect("drag box");
    assert_eq!(
        [
            drawn[0] - surface[0],
            drawn[1] - surface[1],
            drawn[2],
            drawn[3]
        ],
        [10.0, 20.0, 100.0, 50.0]
    );

    rt.update(|s, _| s.browser_send_input(&tab, pointer("up", 110.0, 70.0)));
    rt.frame(0.032);
    assert_eq!(rt.find(&key), None);
}

fn outbox_reply(s: &mut State, tab: &str, reply: Value) -> bool {
    s.browser
        .panes
        .get_mut(tab)
        .unwrap()
        .annotation_next_poll_ms = 0;
    s.browser_poll_annotation_outbox(tab);
    let call = last_call(s, "browser_tab_annotation_outbox");
    s.apply_all([Output::Reply {
        call,
        result: Ok(Some(reply)),
    }])
}

#[test]
fn an_outbox_poll_rebuilds_the_view_only_when_it_brings_items() {
    let (mut s, tab) = annotating(AnnotateTool::ScreenshotArea);
    let empty = outbox_reply(&mut s, &tab, json!({ "items": [], "editable": false }));
    assert!(!empty, "an empty poll is quiet");

    let cancelled = json!({ "items": [
        { "kind": "action", "action": { "kind": "screenshot_area_cancelled" } }
    ] });
    assert!(outbox_reply(&mut s, &tab, cancelled));
    assert_eq!(
        s.browser.session.tabs[&tab].annotate_tool,
        AnnotateTool::Comment
    );
}

#[test]
fn an_input_ack_does_not_rebuild_the_view() {
    let (mut s, tab) = live_tab();
    s.browser_send_input(&tab, pointer("move", 5.0, 5.0));
    let call = last_call(&s, "browser_tab_input");
    assert!(!s.apply_all([Output::Reply {
        call,
        result: Ok(None)
    }]));

    let closed = Output::WatchDelta {
        watch: troupe_protocol::ws::WsWatchName::BrowserScreencast,
        scope: "host-tab-1".into(),
        delta: json!({ "event": "tab_closed", "tabId": "host-tab-1" }),
    };
    assert!(s.apply_all([closed]), "other outputs still rebuild it");
}
