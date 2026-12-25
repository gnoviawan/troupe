//! `host_motion`: what the host brings animates in a real app window, where Rune gives motion a
//! cause. `App::headless_runtime` builds the runtime the way a window does (`runtime_for`), so a
//! commit no input caused is demoted here exactly as on screen; `Runtime::new` would animate it
//! regardless and prove nothing.

use client::ws::{Command, Output};
use model::acp::types::SessionStatus;
use rune::{App, AppSpec, Cx, El, Env, Runtime, Transition, Tx, col, el};
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, SessionSubscribeReply, WsEvent, WsEventType, WsRequestType};

use super::HostMotion;
use crate::State;

/// A window whose rows arrive from a "host" in `poll`, with no input behind them.
#[derive(Default)]
struct Feed {
    rows: u32,
    inbox: u32,
    /// The inbox is a whole transcript (opening a chat), not a live update.
    whole: bool,
    motion: HostMotion,
}

fn feed_view(s: &Feed, cx: &mut Cx<Feed>) -> El {
    s.motion.observe(cx.is_reduced_motion());
    let mut list = col().key("list").w_full();
    for n in 0..s.rows {
        list = list.child(el().key(format!("row-{n}")).size(40.0, 20.0).transition(Transition::opacity()));
    }
    list
}

fn take_inbox(s: &mut Feed) -> bool {
    let changed = s.inbox > 0;
    s.rows += std::mem::take(&mut s.inbox);
    if changed {
        if std::mem::take(&mut s.whole) {
            s.motion.loaded();
        }
        s.motion.note();
    }
    changed
}

/// `poll` as the app had it: the host's data lands and nothing asks for motion.
fn poll_before(s: &mut Feed, _now: f64, _tx: &mut Tx) -> bool {
    take_inbox(s)
}

/// `poll` as the app has it now: `chat_tick` hands the commit to `HostMotion`.
fn poll_now(s: &mut Feed, _now: f64, tx: &mut Tx) -> bool {
    let changed = take_inbox(s);
    s.motion.commit(tx, |_| unreachable!("no plan here"));
    changed
}

fn feed(poll: fn(&mut Feed, f64, &mut Tx) -> bool, reduced: bool) -> Runtime<Feed> {
    let spec = AppSpec { poll: Some(poll), ..AppSpec::new("feed", (400.0, 300.0), Feed::default, feed_view) };
    let mut rt = App::new(spec).headless_runtime((400.0, 300.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(reduced);
    rt.update_if(|s, _| {
        s.rows = 1;
        true
    });
    for _ in 0..4 {
        rt.frame(0.5);
    }
    rt
}

/// Delivers one row as the host would, then the opacity the new row shows 50 ms on.
fn arrive(rt: &mut Runtime<Feed>, whole: bool) -> f32 {
    rt.update_if(|s, _| {
        s.inbox = 1;
        s.whole = whole;
        false
    });
    rt.frame(0.0);
    rt.frame(0.05);
    rt.presented("row-1").expect("the new row is mounted").1
}

#[test]
fn rune_mounts_what_the_host_brings_at_once_unless_the_poll_asks_for_motion() {
    let mut rt = feed(poll_before, false);
    assert_eq!(arrive(&mut rt, false), 1.0, "the toolkit demotes an unprompted commit to instant: the row skips its fade");
}

#[test]
fn a_live_host_update_fades_in_as_a_user_change_does() {
    let mut rt = feed(poll_now, false);
    let opacity = arrive(&mut rt, false);
    assert!(opacity < 0.99, "the row plays its enter transition, at {opacity}");
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let landed = rt.presented("row-1").expect("the row stays").1;
    assert!(landed > 0.999, "and lands, at {landed}");
}

#[test]
fn reduced_motion_lands_a_host_update_at_once() {
    let mut rt = feed(poll_now, true);
    assert_eq!(arrive(&mut rt, false), 1.0);
}

#[test]
fn a_whole_transcript_lands_at_once() {
    let mut rt = feed(poll_now, false);
    assert_eq!(arrive(&mut rt, true), 1.0, "opening a chat shows it in its final state");
    let opacity = arrive_next(&mut rt);
    assert!(opacity < 0.99, "the veto lasts one poll: the next live update animates, at {opacity}");
}

fn arrive_next(rt: &mut Runtime<Feed>) -> f32 {
    rt.update_if(|s, _| {
        s.inbox = 1;
        false
    });
    rt.frame(0.0);
    rt.frame(0.05);
    rt.presented("row-2").expect("the next row is mounted").1
}

// The app itself: a session event the host pushes, through the real `poll` and `view`.

const CHAT: &str = "chat-1";

fn app(reduced: bool) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.install_new_chat(CHAT, "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(crate::poll), ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, crate::view) };
    let mut rt = App::new(spec).init(move || slot.take().expect("one state")).headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(reduced);
    host(&mut rt, WsEventType::UserPrompt, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "content": [{ "type": "text", "text": "run the tests" }] }));
    host(&mut rt, WsEventType::ToolCall, json!({ "agentId": "agent-1", "sessionId": CHAT, "toolCall": { "toolCallId": "run-1", "title": "Run tests", "kind": "execute", "status": "in_progress" } }));
    for _ in 0..20 {
        rt.frame(0.1);
    }
    rt
}

/// One `/ws` session event, applied as `pump` applies it: no input in the window caused it.
fn host(rt: &mut Runtime<State>, kind: WsEventType, payload: Value) {
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent { sid: Some(CHAT.into()), seq: 0, kind, payload }));
        true
    });
}

/// Keys of the turn labels on screen, and whether each is leaving.
fn labels(rt: &Runtime<State>) -> Vec<(String, bool)> {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key.filter(|k| k.starts_with("think/")).map(|k| (k, e.exiting)))
        .collect()
}

fn turn_ends(rt: &mut Runtime<State>) -> Vec<(String, bool)> {
    host(rt, WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "end_turn" }));
    rt.frame(0.0);
    rt.frame(0.03);
    labels(rt)
}

#[test]
fn the_turn_label_swap_the_host_brings_animates() {
    let mut rt = app(false);
    assert_eq!(labels(&rt), vec![("think/Working…".to_owned(), false)], "a running turn says Working…");
    let after = turn_ends(&mut rt);
    assert!(after.iter().any(|(k, exiting)| k == "think/Working…" && *exiting), "the old label leaves on its transition: {after:?}");
    assert!(after.iter().any(|(k, exiting)| k.starts_with("think/Worked") && !*exiting), "the new label is in: {after:?}");
}

#[test]
fn under_reduced_motion_the_turn_label_swaps_at_once() {
    let mut rt = app(true);
    let after = turn_ends(&mut rt);
    assert!(!after.iter().any(|(k, _)| k == "think/Working…"), "the old label is gone at once: {after:?}");
    assert!(after.iter().any(|(k, _)| k.starts_with("think/Worked")), "{after:?}");
}

// Opening a chat: what the host sends of the past lands, and what follows still moves.

/// Every turn the host already holds when the chat opens.
fn past_turns(from_seq: u64) -> Vec<WsEvent> {
    let mut events = Vec::new();
    for n in 2..5 {
        let turn = format!("t{n}");
        for (kind, payload) in [
            (WsEventType::UserPrompt, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "content": [{ "type": "text", "text": format!("question {n}") }] })),
            (WsEventType::MessageChunk, json!({ "agentId": "agent-1", "sessionId": CHAT, "role": "agent", "content": { "type": "text", "text": format!("answer {n}") } })),
            (WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": turn, "stopReason": "end_turn" })),
        ] {
            events.push(WsEvent { sid: Some(CHAT.into()), seq: from_seq + events.len() as u64, kind, payload });
        }
    }
    events
}

fn subscribed(head_seq: u64) -> Output {
    Output::Subscribed(SessionSubscribeReply {
        session_id: CHAT.into(),
        replayed: 0,
        log_epoch: "e".into(),
        head_seq,
        pending_permissions: None,
        pending_questions: None,
        pending_elicitations: None,
        pending_mcp_installs: None,
        comu_state: None,
    })
}

/// The transcript's height on the first frame after `deliver`, and once it rests.
fn heights(rt: &mut Runtime<State>, deliver: impl FnOnce(&mut State)) -> (f32, f32) {
    let mut deliver = Some(deliver);
    rt.update_if(|s, _| {
        if let Some(deliver) = deliver.take() {
            deliver(s);
        }
        true
    });
    rt.frame(0.0);
    rt.frame(0.016);
    let list = |rt: &Runtime<State>| rt.presented("chat-rows-chat-1").expect("the transcript").0[3];
    let first = list(rt);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    (first, list(rt))
}

#[test]
fn turns_replayed_as_a_chat_opens_land_at_their_height() {
    let mut rt = app(false);
    let (first, rest) = heights(&mut rt, |s| {
        s.apply(subscribed(9));
        for event in past_turns(1) {
            s.apply(Output::Event(event));
        }
    });
    assert!((first - rest).abs() < 1.0, "the replay lands: {first} then {rest}");
}

#[test]
fn turns_past_the_replay_still_grow_in() {
    let mut rt = app(false);
    let (first, rest) = heights(&mut rt, |s| {
        s.apply(subscribed(9));
        for event in past_turns(10) {
            s.apply(Output::Event(event));
        }
    });
    assert!(first < rest - 10.0, "live turns grow: {first} then {rest}");
}

#[test]
fn a_recovered_snapshot_lands_at_its_height() {
    let mut rt = app(false);
    let (first, rest) = heights(&mut rt, |s| {
        s.apply(Output::Snapshot(SessionSnapshotEvent {
            session_id: CHAT.into(),
            watermark: 9,
            head_seq: 9,
            log_epoch: "e".into(),
            events: past_turns(1),
            pending_permissions: None,
            pending_questions: None,
            pending_elicitations: None,
            pending_mcp_installs: None,
            comu_state: None,
        }));
    });
    assert!((first - rest).abs() < 1.0, "the snapshot lands: {first} then {rest}");
}

#[test]
fn a_history_read_lands_while_another_chat_streams() {
    let mut rt = app(false);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-2", "agent-2");
        s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
        s.open_chat(CHAT);
        true
    });
    rt.frame(0.05);
    let call = rt
        .state
        .session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::GetSessionPayloadTail, payload, .. } if payload["sessionId"] == CHAT => Some(*call),
            _ => None,
        })
        .expect("the open reads the chat's tail");
    let row = |seq: u64| {
        let role = if seq % 2 == 1 { "user" } else { "agent" };
        json!({ "id": format!("m{seq}"), "role": role, "blocks": [{ "type": "text", "text": format!("line {seq}") }], "streaming": false, "timestamp": 1, "seq": seq })
    };
    let tail = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "lastSeq": 8, "logEpoch": "e", "turnActive": false },
        "messages": (1..=8).map(row).collect::<Vec<_>>(),
    });
    let (first, rest) = heights(&mut rt, |s| {
        s.apply(Output::Reply { call, result: Ok(Some(tail)) });
        s.apply(Output::Event(WsEvent {
            sid: Some("chat-2".into()),
            seq: 5,
            kind: WsEventType::MessageChunk,
            payload: json!({ "agentId": "agent-2", "sessionId": "chat-2", "role": "agent", "content": { "type": "text", "text": "elsewhere" } }),
        }));
    });
    assert!((first - rest).abs() < 1.0, "the history lands: {first} then {rest}");
}
