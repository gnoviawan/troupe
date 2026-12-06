//! `TurnActivity` and `TurnSteps` in the app, fed by the host's `/ws` events as a window gets
//! them: the chevron turns over 250 ms, the reader can fold a running turn, a running turn shows
//! the live compaction or retry line, a long turn windows its steps under "Show N earlier steps",
//! and a step new to the turn rises in (`RowReveal`). Reduced motion lands each at once.

use client::ws::Output;
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsEventType};

use crate::State;
use crate::tests::{present, tap};

const CHAT: &str = "chat-1";

/// A chat whose turn `t1` runs one tool call, through the real `poll` and `view`.
fn chat(reduced: bool) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 7, result: Ok(None) });
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.install_new_chat(CHAT, "agent-1");
    s.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(crate::poll), ..AppSpec::new("Troupe", (1280.0, 800.0), State::default, crate::view) };
    let mut rt = App::new(spec).init(move || slot.take().expect("one state")).headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(reduced);
    host(&mut rt, WsEventType::UserPrompt, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "content": [{ "type": "text", "text": "run the tests" }] }));
    tool(&mut rt, "run-0");
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

/// One `/ws` session event, applied as `pump` applies it: no input in the window caused it.
fn host(rt: &mut Runtime<State>, kind: WsEventType, payload: Value) {
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent { sid: Some(CHAT.into()), seq: 0, kind, payload }));
        true
    });
}

fn tool(rt: &mut Runtime<State>, id: &str) {
    host(rt, WsEventType::ToolCall, json!({ "agentId": "agent-1", "sessionId": CHAT, "toolCall": { "toolCallId": id, "title": "Run tests", "kind": "execute", "status": "in_progress" } }));
}

/// A thought, then narration: two steps of their own after the run.
fn thought(rt: &mut Runtime<State>, words: &str) {
    host(rt, WsEventType::MessageChunk, json!({ "agentId": "agent-1", "sessionId": CHAT, "role": "thought", "content": { "type": "text", "text": words } }));
}

fn narrate(rt: &mut Runtime<State>, words: &str) {
    host(rt, WsEventType::MessageChunk, json!({ "agentId": "agent-1", "sessionId": CHAT, "role": "agent", "content": { "type": "text", "text": words } }));
}

fn key_starting(rt: &Runtime<State>, prefix: &str) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key.filter(|k| k.starts_with(prefix) && !e.exiting))
        .next()
        .unwrap_or_else(|| panic!("an element keyed {prefix}…"))
}

fn turn_rotation(rt: &Runtime<State>) -> f32 {
    let key = key_starting(rt, "activity-chevron-");
    rt.presented_pose(&key).expect("the chevron is drawn").rotation()
}

fn header(rt: &Runtime<State>) -> String {
    key_starting(rt, "activity-toggle-")
}

fn body_shown(rt: &Runtime<State>) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("activity-body-")) && !e.exiting)
}

const QUARTER: f32 = std::f32::consts::FRAC_PI_2;

#[test]
fn the_reader_folds_a_running_turn_and_its_chevron_turns_back_over_time() {
    let mut rt = chat(false);
    assert!(body_shown(&rt), "a running turn opens");
    assert!((turn_rotation(&rt) - QUARTER).abs() < 1e-3, "its chevron points down");
    let toggle = header(&rt);
    tap(&mut rt, &toggle);
    rt.frame(0.06);
    let turning = turn_rotation(&rt);
    assert!(turning > 0.01 && turning < QUARTER - 0.01, "the chevron turns over time: {turning}");
    settle(&mut rt);
    assert!(turn_rotation(&rt).abs() < 1e-3, "and lands pointing right");
    assert!(!body_shown(&rt), "the running turn stays folded");
    tool(&mut rt, "run-1");
    settle(&mut rt);
    assert!(!body_shown(&rt), "a new step does not reopen it");
}

#[test]
fn a_turn_folded_while_running_stays_folded_when_it_ends_with_no_reply() {
    let mut rt = chat(false);
    let toggle = header(&rt);
    tap(&mut rt, &toggle);
    settle(&mut rt);
    host(&mut rt, WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "end_turn" }));
    settle(&mut rt);
    assert!(!body_shown(&rt), "it ended with no reply: the pick holds");
}

#[test]
fn under_reduced_motion_the_chevron_turns_at_once() {
    let mut rt = chat(true);
    let toggle = header(&rt);
    tap(&mut rt, &toggle);
    assert!(turn_rotation(&rt).abs() < 1e-3, "no turn under reduced motion");
}

#[test]
fn the_fold_glides_shut_on_the_accordion_tween() {
    let mut rt = chat(false);
    for n in 0..4 {
        thought(&mut rt, &format!("thinking {n}"));
        narrate(&mut rt, &format!("step {n}"));
    }
    settle(&mut rt);
    let toggle = header(&rt);
    let row = |rt: &Runtime<State>| rt.presented("chat-rows-chat-1").expect("the list").0[3];
    let open = row(&rt);
    tap(&mut rt, &toggle);
    rt.frame(0.05);
    let shutting = row(&rt);
    settle(&mut rt);
    let shut = row(&rt);
    assert!(shut < open - 10.0, "the turn folds: {shut} < {open}");
    assert!(shutting > shut + 1.0, "over time, not at once: {shut} < {shutting}");
}

#[test]
fn a_running_turn_shows_the_compaction_and_retry_line() {
    let mut rt = chat(false);
    host(&mut rt, WsEventType::SessionInfoUpdate, json!({ "sessionId": CHAT, "compaction": { "status": "started" } }));
    settle(&mut rt);
    assert!(present(&rt, "think/Compacting context"), "the turn says Compacting context");
    host(&mut rt, WsEventType::SessionInfoUpdate, json!({ "sessionId": CHAT, "retry": { "attempt": 2 } }));
    settle(&mut rt);
    assert!(present(&rt, "think/Retrying, attempt 2"), "a retry wins over compaction");
}

#[test]
fn a_long_turn_windows_its_steps() {
    let mut rt = chat(true);
    // The run (its first thought joins it), then 44 thought/narration pairs and a last
    // narration: 90 steps.
    for n in 0..45 {
        thought(&mut rt, &format!("thinking {n}"));
        narrate(&mut rt, &format!("step {n}"));
    }
    settle(&mut rt);
    let earlier = key_starting(&rt, "activity-earlier-");
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(earlier.as_str())).and_then(|e| e.label).expect("a label");
    assert_eq!(label, "Show 50 earlier steps", "the newest 40 show");
    // The button sits above the fold of a transcript pinned to its end, so this presses it the
    // way its handler does (`Reader::show_earlier`, covered in `ui` too).
    let turn = earlier.trim_start_matches("activity-earlier-").to_owned();
    rt.update_if(|s, _| {
        s.chat.reader.show_earlier(&turn);
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, &earlier), "every step shows");
}

#[test]
fn a_new_thought_rises_into_the_turn() {
    let mut rt = chat(false);
    narrate(&mut rt, "first");
    settle(&mut rt);
    thought(&mut rt, "a new thought");
    rt.frame(0.0);
    rt.frame(0.03);
    let key = key_starting(&rt, "step-activity:");
    let (rect, opacity) = rt.presented(&key).expect("the new step is drawn");
    assert!(opacity < 0.99, "it fades in: {opacity}");
    settle(&mut rt);
    let (rest, landed) = rt.presented(&key).expect("the step stays");
    assert!(landed > 0.999, "and lands: {landed}");
    assert!(rect[1] > rest[1] + 0.1, "rising into place: {} > {}", rect[1], rest[1]);
}

#[test]
fn under_reduced_motion_a_new_thought_shows_whole() {
    let mut rt = chat(true);
    narrate(&mut rt, "first");
    settle(&mut rt);
    thought(&mut rt, "a new thought");
    rt.frame(0.0);
    rt.frame(0.03);
    let key = key_starting(&rt, "step-activity:");
    assert_eq!(rt.presented(&key).expect("the new step is drawn").1, 1.0);
}
