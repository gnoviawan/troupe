use client::ws::{Command, Output};
use model::chat_activity::LiveState;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::new_chat::QuickView;
use crate::tests::connected;

fn record(busy: bool, unread: bool, seq: Option<u64>) -> Value {
    let turn_end = seq.map(|seq| json!({ "seq": seq, "logEpoch": "e1" }));
    json!({ "busy": busy, "needsYou": false, "unread": unread, "turnEnd": turn_end, "projectId": "p-a" })
}

fn watched(sessions: Value) -> State {
    let mut s = connected();
    s.apply(Output::WatchState {
        watch: WsWatchName::ChatActivity,
        scope: String::new(),
        state: json!({ "sessions": sessions }),
    });
    s
}

fn delta(s: &mut State, session_id: &str, record: Value) {
    let mut delta = record;
    delta["sessionId"] = json!(session_id);
    s.apply(Output::WatchDelta {
        watch: WsWatchName::ChatActivity,
        scope: String::new(),
        delta,
    });
}

/// The `mark_chat_read` calls sent so far: (call, payload).
fn marks(s: &State) -> Vec<(u64, Value)> {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                call,
                kind: WsRequestType::MarkChatRead,
                payload,
                ..
            } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn payloads(s: &State) -> Vec<Value> {
    marks(s).into_iter().map(|(_, p)| p).collect()
}

fn show(s: &mut State, session_id: &str) {
    s.new_chat.quick = Some(QuickView::Chat(session_id.into()));
}

#[test]
fn showing_an_unread_finished_chat_reports_it_read_once() {
    let mut s = watched(
        json!({ "chat-2": record(false, true, Some(4)), "chat-3": record(false, true, Some(6)) }),
    );
    s.rail_read_marker();
    assert!(payloads(&s).is_empty(), "nothing is shown yet");
    show(&mut s, "chat-2");
    s.rail_read_marker();
    s.rail_read_marker();
    assert_eq!(
        payloads(&s),
        [json!({ "sessionId": "chat-2", "seq": 4, "logEpoch": "e1" })]
    );
    // A later turn end on the shown chat is reported too.
    delta(&mut s, "chat-2", record(false, true, Some(11)));
    s.rail_read_marker();
    assert_eq!(
        payloads(&s)[1],
        json!({ "sessionId": "chat-2", "seq": 11, "logEpoch": "e1" })
    );
    assert_eq!(payloads(&s).len(), 2);
}

#[test]
fn once_the_host_reports_it_read_switching_away_keeps_the_dot_off() {
    let mut s = watched(json!({ "chat-2": record(false, true, Some(4)) }));
    assert_eq!(s.chat_live_state("chat-2"), LiveState::Done);
    show(&mut s, "chat-2");
    s.rail_read_marker();
    assert_eq!(
        s.chat_live_state("chat-2"),
        LiveState::Idle,
        "a shown chat hides its own dot"
    );
    let (call, _) = marks(&s)[0];
    s.apply(Output::Reply {
        call,
        result: Ok(Some(
            json!({ "sessionId": "chat-2", "seq": 4, "logEpoch": "e1" }),
        )),
    });
    delta(&mut s, "chat-2", record(false, false, Some(4)));
    s.new_chat.quick = None;
    s.rail_read_marker();
    assert_eq!(s.chat_live_state("chat-2"), LiveState::Idle);
    assert_eq!(marks(&s).len(), 1);
}

#[test]
fn a_chat_that_is_not_finished_and_unread_sends_nothing() {
    let mut s = watched(
        json!({ "busy": record(true, false, None), "read": record(false, false, Some(9)) }),
    );
    for id in ["busy", "read", "unknown"] {
        show(&mut s, id);
        s.rail_read_marker();
    }
    assert!(payloads(&s).is_empty());
}

#[test]
fn an_unfocused_or_hidden_window_reads_nothing_and_catches_up() {
    let mut s = watched(json!({ "chat-2": record(false, true, Some(4)) }));
    show(&mut s, "chat-2");
    s.notify.focused = false;
    s.rail_read_marker();
    s.notify.focused = true;
    s.notify.visible = false;
    s.rail_read_marker();
    assert!(payloads(&s).is_empty());
    s.notify.visible = true;
    s.rail_read_marker();
    assert_eq!(
        payloads(&s),
        [json!({ "sessionId": "chat-2", "seq": 4, "logEpoch": "e1" })]
    );
}

#[test]
fn a_failed_mark_is_resent_after_a_second_while_still_unread() {
    let mut s = watched(json!({ "chat-2": record(false, true, Some(4)) }));
    show(&mut s, "chat-2");
    s.rail_read_marker();
    let fail = |call| Output::Reply {
        call,
        result: Err(WsError {
            code: "TIMEOUT".into(),
            message: "slow".into(),
            details: None,
        }),
    };
    s.apply(fail(marks(&s)[0].0));
    assert_eq!(s.rail_read_tick(10.0), Some(11.0));
    s.rail_read_marker();
    assert_eq!(marks(&s).len(), 1, "the failed point waits for its resend");
    assert_eq!(s.rail_read_tick(11.0), None);
    assert_eq!(marks(&s).len(), 2);
    // A second failure waits 5 s; the host calls it read meanwhile, so nothing is resent.
    s.apply(fail(marks(&s)[1].0));
    assert_eq!(s.rail_read_tick(20.0), Some(25.0));
    delta(&mut s, "chat-2", record(false, false, Some(4)));
    assert_eq!(s.rail_read_tick(25.0), None);
    assert_eq!(marks(&s).len(), 2);
    assert!(s.rail.read.sent.is_empty());
}

#[test]
fn spent_resends_wait_for_the_next_show_or_a_newer_turn_end() {
    let mut s = watched(json!({ "chat-2": record(false, true, Some(4)) }));
    show(&mut s, "chat-2");
    s.rail_read_marker();
    let fail = |call| Output::Reply {
        call,
        result: Err(WsError {
            code: "TIMEOUT".into(),
            message: "slow".into(),
            details: None,
        }),
    };
    let mut now = 0.0;
    for _ in 0..3 {
        s.apply(fail(marks(&s).last().unwrap().0));
        let due = s.rail_read_tick(now).unwrap();
        now = due;
        s.rail_read_tick(now);
    }
    assert_eq!(marks(&s).len(), 4, "the first send and three resends");
    s.apply(fail(marks(&s)[3].0));
    for _ in 0..3 {
        s.rail_read_marker();
        assert_eq!(s.rail_read_tick(now), None);
    }
    assert_eq!(
        marks(&s).len(),
        4,
        "no new round while the chat stays shown"
    );
    // Shown again: one new send.
    s.new_chat.quick = None;
    s.rail_read_marker();
    show(&mut s, "chat-2");
    s.rail_read_marker();
    assert_eq!(marks(&s).len(), 5);
    assert_eq!(
        payloads(&s)[4],
        json!({ "sessionId": "chat-2", "seq": 4, "logEpoch": "e1" })
    );
}
