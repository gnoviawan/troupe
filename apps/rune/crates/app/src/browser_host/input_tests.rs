//! Input pacing: one pointer move in flight per tab.

use client::link::Status;
use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::tests::{accept_local_probe, state_with_project};
use crate::State;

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
            } if kind == "browser_tab_input" => {
                let event = &payload["event"];
                let action = event["action"].as_str().unwrap_or_default();
                let x = event["x"].as_f64().unwrap_or_default();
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
