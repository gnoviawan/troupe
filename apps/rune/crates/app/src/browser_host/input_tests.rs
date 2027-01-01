//! Input and screencast pacing: one pointer move in flight per tab, and one
//! decode per tab per batch of host outputs.

use base64::Engine;
use client::link::Status;
use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsWatchName};

use super::tests::{accept_local_probe, state_with_project, stop_agent};
use crate::State;

const BANDS_1280X800: &[u8] = include_bytes!("../../../ui/src/browser/testdata/frame-colors.jpg");
const RED_32X16: &[u8] = include_bytes!("../../../ui/src/browser/testdata/frame-small.jpg");

/// A user tab whose host tab `host-tab-1` is open, with the sent queue cleared.
fn state_with_open_tab() -> (State, String) {
    let mut s = state_with_project();
    s.open_browser_tab(None, Some("127.0.0.1:8199/".into()));
    accept_local_probe(&mut s, true);
    let tab = s.browser.focused.clone().expect("tab");
    let open = s
        .session
        .sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall { call, kind, .. } if kind == "browser_tab_open" => Some(*call),
            _ => None,
        })
        .expect("browser_tab_open sent");
    s.apply(Output::Reply {
        call: open,
        result: Ok(Some(json!({ "tabId": "host-tab-1" }))),
    });
    s.session.sync.sent.clear();
    (s, tab)
}

fn pointer(action: &str, x: f64) -> Value {
    json!({
        "kind": "pointer",
        "action": action,
        "x": x,
        "y": 10.0,
        "button": "left",
        "buttons": 1,
        "clickCount": 1,
        "modifiers": 0,
    })
}

fn touch(action: &str, x: f64) -> Value {
    let points = if action == "end" {
        json!([])
    } else {
        json!([{ "x": x, "y": 10.0, "id": 0 }])
    };
    json!({ "kind": "touch", "action": action, "points": points, "modifiers": 0 })
}

fn wheel(x: f64) -> Value {
    json!({ "kind": "wheel", "x": x, "y": 10.0, "deltaX": 0.0, "deltaY": 40.0, "modifiers": 0 })
}

/// Each `browser_tab_input` sent, oldest first, as `(call, "action@x")`.
fn inputs(s: &State) -> Vec<(u64, String)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::RawCall {
                call,
                kind,
                payload,
                ..
            } if kind == "browser_tab_input" => {
                let event = &payload["event"];
                let action = event["action"]
                    .as_str()
                    .or(event["kind"].as_str())
                    .unwrap_or_default();
                let x = event["x"]
                    .as_f64()
                    .or(event["points"][0]["x"].as_f64())
                    .unwrap_or_default();
                Some((*call, format!("{action}@{x}")))
            }
            _ => None,
        })
        .collect()
}

fn sent(s: &State) -> Vec<String> {
    inputs(s).into_iter().map(|(_, input)| input).collect()
}

fn answer(s: &mut State, call: u64, ok: bool) {
    let result = if ok {
        Ok(None)
    } else {
        Err(WsError {
            code: "cdp_failed".into(),
            message: "the page went away".into(),
            details: None,
        })
    };
    s.apply(Output::Reply { call, result });
}

#[test]
fn moves_made_while_one_is_in_flight_collapse_to_the_newest() {
    let (mut s, tab) = state_with_open_tab();
    for x in [1.0, 2.0, 3.0, 4.0] {
        s.browser_send_input(&tab, pointer("move", x));
    }
    assert_eq!(sent(&s), ["move@1"]);

    let first = inputs(&s)[0].0;
    answer(&mut s, first, true);
    assert_eq!(sent(&s), ["move@1", "move@4"]);

    let second = inputs(&s)[1].0;
    answer(&mut s, second, true);
    s.browser_send_input(&tab, pointer("move", 5.0));
    assert_eq!(
        sent(&s),
        ["move@1", "move@4", "move@5"],
        "the settled slot takes the next move at once"
    );
}

#[test]
fn a_press_sends_the_queued_move_first() {
    let (mut s, tab) = state_with_open_tab();
    s.browser_send_input(&tab, pointer("move", 1.0));
    s.browser_send_input(&tab, pointer("move", 2.0));
    s.browser_send_input(&tab, pointer("move", 3.0));
    s.browser_send_input(&tab, pointer("down", 3.0));
    s.browser_send_input(&tab, pointer("up", 3.0));
    assert_eq!(sent(&s), ["move@1", "move@3", "down@3", "up@3"]);

    let first = inputs(&s)[0].0;
    answer(&mut s, first, true);
    assert_eq!(
        sent(&s),
        ["move@1", "move@3", "down@3", "up@3"],
        "nothing was left queued"
    );
}

#[test]
fn a_swipe_released_while_its_last_move_waits_still_reaches_the_final_point() {
    let (mut s, tab) = state_with_open_tab();
    s.browser_send_input(&tab, touch("start", 10.0));
    s.browser_send_input(&tab, touch("move", 20.0));
    s.browser_send_input(&tab, touch("move", 200.0));
    s.browser_send_input(&tab, touch("end", 0.0));
    assert_eq!(sent(&s), ["start@10", "move@20", "move@200", "end@0"]);
}

#[test]
fn a_flushed_moves_reply_does_not_free_the_slot() {
    let (mut s, tab) = state_with_open_tab();
    s.browser_send_input(&tab, pointer("move", 1.0));
    s.browser_send_input(&tab, pointer("move", 2.0));
    s.browser_send_input(&tab, wheel(2.0));
    s.browser_send_input(&tab, pointer("move", 3.0));
    assert_eq!(sent(&s), ["move@1", "move@2", "wheel@2"]);

    let flushed = inputs(&s)[1].0;
    answer(&mut s, flushed, true);
    assert_eq!(
        sent(&s),
        ["move@1", "move@2", "wheel@2"],
        "move@1 still holds the slot"
    );

    let first = inputs(&s)[0].0;
    answer(&mut s, first, true);
    assert_eq!(sent(&s), ["move@1", "move@2", "wheel@2", "move@3"]);
}

#[test]
fn a_failed_move_still_frees_the_slot() {
    let (mut s, tab) = state_with_open_tab();
    s.browser_send_input(&tab, pointer("move", 1.0));
    s.browser_send_input(&tab, pointer("move", 2.0));
    let first = inputs(&s)[0].0;
    answer(&mut s, first, false);
    assert_eq!(sent(&s), ["move@1", "move@2"]);

    let second = inputs(&s)[1].0;
    answer(&mut s, second, false);
    s.browser_send_input(&tab, pointer("move", 3.0));
    assert_eq!(sent(&s), ["move@1", "move@2", "move@3"]);
}

#[test]
fn a_reconnect_frees_a_move_whose_reply_was_lost() {
    let (mut s, tab) = state_with_open_tab();
    s.browser_send_input(&tab, pointer("move", 1.0));
    s.browser_send_input(&tab, pointer("move", 2.0));
    s.apply(Output::Status(Status::Reconnecting {
        tries: 1,
        delay_s: 1.0,
    }));
    s.apply(Output::Status(Status::Live));
    s.browser_send_input(&tab, pointer("move", 3.0));
    assert_eq!(
        sent(&s),
        ["move@1", "move@3"],
        "the move queued before the drop is dropped"
    );
}

#[test]
fn moves_and_wheels_on_a_stalled_link_keep_one_move_outstanding() {
    let (mut s, tab) = state_with_open_tab();
    for i in 0..300 {
        let x = f64::from(i);
        s.browser_send_input(&tab, pointer("move", x));
        s.browser_send_input(&tab, wheel(x));
    }
    let moves = sent(&s)
        .iter()
        .filter(|input| input.starts_with("move@"))
        .count();
    let wheels = sent(&s)
        .iter()
        .filter(|input| input.starts_with("wheel@"))
        .count();
    assert_eq!(
        (moves, wheels),
        (300, 300),
        "each wheel sends at most the one move queued before it"
    );
    assert_eq!(sent(&s)[..4], ["move@0", "wheel@0", "move@1", "wheel@1"]);

    s.browser_send_input(&tab, pointer("move", 400.0));
    let flushed: Vec<u64> = inputs(&s)[1..].iter().map(|(call, _)| *call).collect();
    for call in flushed {
        answer(&mut s, call, true);
    }
    assert_eq!(
        sent(&s).len(),
        600,
        "move@0 is the one tracked move, so move@400 still waits"
    );

    let first = inputs(&s)[0].0;
    answer(&mut s, first, true);
    assert_eq!(sent(&s).last().map(String::as_str), Some("move@400"));
}

fn frame(jpeg: &[u8]) -> Output {
    frame_for("host-tab-1", jpeg)
}

fn frame_for(host_tab: &str, jpeg: &[u8]) -> Output {
    Output::WatchDelta {
        watch: WsWatchName::BrowserScreencast,
        scope: host_tab.into(),
        delta: json!({
            "format": "jpeg",
            "data": base64::engine::general_purpose::STANDARD.encode(jpeg),
        }),
    }
}

#[test]
fn only_the_newest_frame_of_a_batch_is_decoded() {
    let (mut s, tab) = state_with_open_tab();
    s.browser.panes.get_mut(&tab).unwrap().measured = (800.0, 600.0);
    let (_, generation) = s.browser.panes[&tab].pixels.signature();

    s.apply_all([frame(BANDS_1280X800), frame(RED_32X16)]);
    let pane = &s.browser.panes[&tab];
    assert!(pane.has_frame);
    assert_eq!(pane.pixels.size(), (32, 16));
    assert_eq!(
        pane.pixels.signature().1 - generation,
        1,
        "one decode for two frames"
    );
}

#[test]
fn a_frame_batched_before_its_tab_closed_is_not_shown() {
    let (mut s, tab) = state_with_open_tab();
    s.browser.panes.get_mut(&tab).unwrap().measured = (800.0, 600.0);
    s.apply_all([
        frame(RED_32X16),
        Output::WatchDelta {
            watch: WsWatchName::BrowserScreencast,
            scope: "host-tab-1".into(),
            delta: json!({ "event": "tab_closed", "tabId": "host-tab-1" }),
        },
    ]);
    let pane = &s.browser.panes[&tab];
    assert!(!pane.has_frame);
    assert_eq!(pane.pixels.size(), (0, 0));
}

#[test]
fn a_superseded_frame_is_never_decoded_even_when_the_newest_fails() {
    let (mut s, tab) = state_with_open_tab();
    s.browser.panes.get_mut(&tab).unwrap().measured = (800.0, 600.0);
    s.apply_all([frame(RED_32X16), frame(b"not a jpeg")]);
    let pane = &s.browser.panes[&tab];
    assert!(!pane.has_frame);
    assert_eq!(pane.pixels.size(), (0, 0));
}

#[test]
fn a_frame_batched_with_a_failed_reattach_is_not_shown() {
    let mut s = state_with_project();
    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 1,
        kind: "browser_agent_tab".into(),
        payload: json!({
            "action": "opened",
            "tabId": "agent-tab-9",
            "sessionId": "sess-1",
            "projectId": "proj-1",
            "url": "https://example.com"
        }),
    });
    let attach = s
        .session
        .sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall { call, kind, .. } if kind == "browser_tab_attach" => Some(*call),
            _ => None,
        })
        .expect("browser_tab_attach sent");
    stop_agent(&mut s, true);
    s.browser_send_input("agent-tab-9", pointer("move", 1.0));
    s.browser_send_input("agent-tab-9", pointer("move", 2.0));
    let stale_move = inputs(&s)[0].0;
    s.browser.panes.get_mut("agent-tab-9").unwrap().measured = (800.0, 600.0);
    s.apply_all([
        frame_for("agent-tab-9", RED_32X16),
        Output::Reply {
            call: attach,
            result: Err(WsError {
                code: "closed".into(),
                message: "gone".into(),
                details: None,
            }),
        },
    ]);
    let pane = &s.browser.panes["agent-tab-9"];
    assert!(!pane.has_frame);
    assert_eq!(pane.pixels.size(), (0, 0));

    s.apply(Output::RawEvent {
        sid: Some("sess-1".into()),
        seq: 2,
        kind: "browser_agent_tab".into(),
        payload: json!({
            "action": "opened",
            "tabId": "agent-tab-9",
            "sessionId": "sess-1",
            "projectId": "proj-1",
            "url": "https://example.com"
        }),
    });
    stop_agent(&mut s, true);
    s.browser_send_input("agent-tab-9", pointer("move", 3.0));
    assert_eq!(
        sent(&s),
        ["move@3"],
        "the reopened tab is not wedged behind the lost move"
    );
    s.browser_send_input("agent-tab-9", pointer("move", 4.0));
    answer(&mut s, stale_move, true);
    assert_eq!(
        sent(&s),
        ["move@3"],
        "the failed page's move reply leaves move@3 holding the slot"
    );

    let current = inputs(&s)[0].0;
    answer(&mut s, current, true);
    assert_eq!(sent(&s), ["move@3", "move@4"]);
}
