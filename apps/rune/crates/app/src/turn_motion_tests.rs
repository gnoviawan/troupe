//! `TurnActivity` and `TurnSteps` in the app, fed by the host's `/ws` events as a window gets
//! them: the chevron turns over 250 ms, the reader can fold a running turn, a running turn shows
//! the live compaction or retry line, a long turn windows its steps under "Show N earlier steps",
//! a step that arrived live rises in (`RowReveal`) and one already seen mounts in place, a
//! subagent draws no card in the turn (the agents tray holds it), and a tool card's result glides open
//! and shut. Reduced motion lands each at once.

use client::ws::Output;
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsEventType};
use ui::chat::subagents::FixedClock;

use crate::State;
use crate::tests::{present, tap};

const CHAT: &str = "chat-1";

/// A chat whose turn `t1` runs one tool call, through the real `poll` and `view`.
fn chat(reduced: bool) -> (Runtime<State>, FixedClock) {
    // The enter window, among others, reads it.
    let clock = FixedClock::at(1_000_000.0);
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
    tool(&mut rt, "run-0");
    settle(&mut rt);
    (rt, clock)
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
        .filter_map(|e| e.key.filter(|k| k.starts_with(prefix) && !k.ends_with("-unblur") && !e.exiting))
        .next()
        .unwrap_or_else(|| panic!("an element keyed {prefix}…"))
}

fn chevron(rt: &Runtime<State>) -> rune::Pose {
    let key = key_starting(rt, "activity-chevron-");
    rt.presented_pose(&key).expect("the chevron is drawn")
}

/// No keyed element turns a layer: a non-zero presented rotation is what opens one
/// (`NeedsGpu::TurnedLayer`), and the web client's CPU canvas stops repainting at it. The
/// chevron turns its glyph instead (`icon_rotation`), which every canvas draws.
pub(crate) fn assert_no_turned_layer<S: 'static>(rt: &Runtime<S>) {
    for key in rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key) {
        if let Some(pose) = rt.presented_pose(&key) {
            assert!(pose.rotation().abs() < 1e-6, "{key} turns a layer by {}", pose.rotation());
        }
    }
    let (w, h) = rt.window_viewport();
    let refused = rune::render::cpu_boot::Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w as u32, h as u32), rt.clear_color())
        .srgb_blend(true)
        .fade_stops(rt.fade_stops())
        .needs_gpu();
    assert_eq!(refused, None, "the web client's CPU canvas would refuse this frame");
}

fn header(rt: &Runtime<State>) -> String {
    key_starting(rt, "activity-toggle-")
}

fn body_shown(rt: &Runtime<State>) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("activity-body-")) && !e.exiting)
}

#[test]
fn the_reader_folds_a_running_turn_and_its_chevron_turns_back_over_time() {
    let (mut rt, _clock) = chat(false);
    assert!(body_shown(&rt), "a running turn opens");
    assert!(!chevron(&rt).moving(), "its chevron rests pointing down");
    assert_no_turned_layer(&rt);
    let toggle = header(&rt);
    tap(&mut rt, &toggle);
    rt.frame(0.06);
    assert!(chevron(&rt).moving(), "the chevron turns over time");
    assert_no_turned_layer(&rt);
    settle(&mut rt);
    assert!(!chevron(&rt).moving(), "and lands pointing right");
    assert!(!body_shown(&rt), "the running turn stays folded");
    tool(&mut rt, "run-1");
    settle(&mut rt);
    assert!(!body_shown(&rt), "a new step does not reopen it");
}

#[test]
fn a_turn_folded_while_running_stays_folded_when_it_ends_with_no_reply() {
    let (mut rt, _clock) = chat(false);
    let toggle = header(&rt);
    tap(&mut rt, &toggle);
    settle(&mut rt);
    host(&mut rt, WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "end_turn" }));
    settle(&mut rt);
    assert!(!body_shown(&rt), "it ended with no reply: the pick holds");
}

#[test]
fn under_reduced_motion_the_chevron_turns_at_once() {
    let (mut rt, _clock) = chat(true);
    let toggle = header(&rt);
    tap(&mut rt, &toggle);
    assert!(!chevron(&rt).moving(), "no turn under reduced motion");
}

#[test]
fn the_fold_glides_shut_on_the_accordion_tween() {
    let (mut rt, _clock) = chat(false);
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
    let (mut rt, _clock) = chat(false);
    host(&mut rt, WsEventType::SessionInfoUpdate, json!({ "sessionId": CHAT, "compaction": { "status": "started" } }));
    settle(&mut rt);
    assert!(present(&rt, "think/Compacting context"), "the turn says Compacting context");
    host(&mut rt, WsEventType::SessionInfoUpdate, json!({ "sessionId": CHAT, "retry": { "attempt": 2 } }));
    settle(&mut rt);
    assert!(present(&rt, "think/Retrying, attempt 2"), "a retry wins over compaction");
}

#[test]
fn a_long_turn_windows_its_steps() {
    let (mut rt, _clock) = chat(true);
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
        s.session.chat.reader.show_earlier(&turn);
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, &earlier), "every step shows");
}

#[test]
fn a_new_thought_rises_into_the_turn() {
    let (mut rt, _clock) = chat(false);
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
    let (mut rt, _clock) = chat(true);
    narrate(&mut rt, "first");
    settle(&mut rt);
    thought(&mut rt, "a new thought");
    rt.frame(0.0);
    rt.frame(0.03);
    let key = key_starting(&rt, "step-activity:");
    assert_eq!(rt.presented(&key).expect("the new step is drawn").1, 1.0);
}

fn opacity(rt: &Runtime<State>, key: &str) -> f32 {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).1
}

#[test]
fn a_turn_reopened_after_the_enter_window_does_not_replay_its_steps() {
    let (mut rt, clock) = chat(false);
    narrate(&mut rt, "first");
    settle(&mut rt);
    thought(&mut rt, "a new thought");
    settle(&mut rt);
    let key = key_starting(&rt, "step-activity:");
    let toggle = header(&rt);
    tap(&mut rt, &toggle);
    settle(&mut rt);
    clock.pass(1500.0);
    tap(&mut rt, &toggle);
    rt.frame(0.0);
    rt.frame(0.03);
    assert!(opacity(&rt, &key) > 0.999, "a step seen 1.5 s ago mounts in place: {}", opacity(&rt, &key));
}

#[test]
fn a_member_that_joined_a_folded_run_mounts_in_place_when_it_opens() {
    let (mut rt, clock) = chat(false);
    tool(&mut rt, "run-1");
    settle(&mut rt);
    clock.pass(1500.0);
    tap(&mut rt, "run-run-0-toggle");
    rt.frame(0.0);
    rt.frame(0.03);
    assert!(opacity(&rt, "run-run-0-step-run-1") > 0.999, "it arrived 1.5 s ago, while the run was folded");
}

#[test]
fn steps_leaving_the_window_go_at_once() {
    let (mut rt, _clock) = chat(false);
    // The run (with the first thought), then 41 more steps: 42, two hidden.
    for n in 0..21 {
        thought(&mut rt, &format!("thinking {n}"));
        narrate(&mut rt, &format!("step {n}"));
    }
    settle(&mut rt);
    thought(&mut rt, "one more");
    narrate(&mut rt, "and more");
    rt.frame(0.0);
    rt.frame(0.016);
    let fading: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("step-activity:")))
        .filter_map(|e| e.key)
        .filter(|k| rt.presented(k).is_some_and(|(_, o)| o > 0.001))
        .collect();
    assert!(fading.is_empty(), "`RowReveal` has no exit: {fading:?}");
}

/// Subagent `a`, launched in the running turn.
fn launch_subagent(rt: &mut Runtime<State>) {
    let record = json!({ "id": "sub-a", "title": "Task a", "background": false, "source": "acp-rfd", "activity": "running", "end": null,
        "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false } });
    host(rt, WsEventType::ToolCall, json!({ "agentId": "agent-1", "sessionId": CHAT, "toolCall": { "toolCallId": "a", "title": "Task", "kind": "think", "status": "in_progress", "subagent": record } }));
    settle(rt);
}

#[test]
fn a_turn_with_a_subagent_draws_no_card_for_it_folded_or_open() {
    for still in [false, true] {
        let (mut rt, _clock) = chat(still);
        launch_subagent(&mut rt);
        let toggle = header(&rt);
        let cards = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).filter(|k| k.starts_with("turn-subagents-") || k.starts_with("subagent-group-") || k.starts_with("subagent-row-")).count();
        assert_eq!(cards(&rt), 0, "an open turn draws none: its row is in the agents tray");
        tap(&mut rt, &toggle);
        settle(&mut rt);
        assert_eq!(cards(&rt), 0, "nor does the folded turn once its steps have left");
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("agents-tray-chat-1-toggle")), "the tray above the composer holds it");
    }
}

#[test]
fn a_tool_result_glides_shut() {
    let (mut rt, _clock) = chat(false);
    let output = (0..12).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
    host(&mut rt, WsEventType::ToolCall, json!({ "agentId": "agent-1", "sessionId": CHAT, "toolCall": { "toolCallId": "out-1", "title": "Run tests", "kind": "execute", "status": "completed", "rawOutput": output } }));
    settle(&mut rt);
    tap(&mut rt, "run-run-0-toggle");
    settle(&mut rt);
    tap(&mut rt, "tool-out-1-toggle");
    settle(&mut rt);
    assert!(present(&rt, "tool-out-1-detail"), "the result opens");
    tap(&mut rt, "tool-out-1-toggle");
    rt.frame(0.05);
    let leaving = rt.elements().into_iter().any(|e| e.exiting && e.key.as_deref() == Some("tool-out-1-detail"));
    assert!(leaving, "the result leaves over the fold, not at once");
    settle(&mut rt);
    assert!(!present(&rt, "tool-out-1-detail"), "then it is gone");
}

/// A running turn whose reply, longer than the window, streamed in at the end of its steps.
fn long_reply(reduced: bool) -> (Runtime<State>, FixedClock, String) {
    let (mut rt, clock) = chat(reduced);
    for n in 0..40 {
        narrate(&mut rt, &format!("Paragraph number {n} of the answer.\n\n"));
    }
    settle(&mut rt);
    let key = key_starting(&rt, "md-");
    (rt, clock, key)
}

/// Where the reply ends and how opaque it is, of the one that is not leaving.
fn reply_end(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let (rect, opacity) = rt.presented(key).expect("the reply is drawn");
    (rect[1] + rect[3], opacity)
}

#[test]
fn a_finished_reply_stays_in_place_as_its_turn_folds() {
    let (mut rt, _clock, key) = long_reply(false);
    let (streamed, _) = reply_end(&rt, &key);
    host(&mut rt, WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "end_turn" }));
    let mut ends = Vec::new();
    for n in 0..60 {
        rt.frame(if n == 0 { 0.0 } else { 0.016 });
        assert!(!rt.elements().iter().any(|e| e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("activity-body-"))), "frame {n}: the steps fold at once");
        let (end, opacity) = reply_end(&rt, &key);
        assert_eq!(opacity, 1.0, "frame {n}: the reply shows whole");
        ends.push(end);
    }
    assert!(!body_shown(&rt), "the turn folded");
    let rest = ends[59];
    assert!(ends.iter().all(|end| (end - rest).abs() < 0.5), "the reply never slides: {ends:?}");
    assert!((0.0..90.0).contains(&(streamed - rest)), "and ends where it was read, over its actions: {streamed} then {rest}");
}

#[test]
fn the_next_turn_keeps_its_motion_after_a_reply_landed() {
    let (mut rt, _clock, _key) = long_reply(false);
    host(&mut rt, WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "end_turn" }));
    settle(&mut rt);
    host(&mut rt, WsEventType::UserPrompt, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t2", "content": [{ "type": "text", "text": "again" }] }));
    narrate(&mut rt, "first");
    settle(&mut rt);
    thought(&mut rt, "a new thought");
    rt.frame(0.0);
    rt.frame(0.03);
    let key = key_starting(&rt, "step-activity:");
    assert!(opacity(&rt, &key) < 0.99, "a step that arrives live still fades in");
}

/// Steps the window until the transcript stands still; returns how long it moved, in seconds.
fn moves_for(rt: &mut Runtime<State>) -> f32 {
    let rows = format!("chat-rows-{CHAT}");
    let place = |rt: &Runtime<State>| rt.presented(&rows).expect("the transcript").0;
    let (mut last, mut moved, mut now) = (place(rt), 0.0, 0.0);
    while now - moved < 1.0 && now < 120.0 {
        rt.frame(0.016);
        now += 0.016;
        let at = place(rt);
        if at != last {
            (last, moved) = (at, now);
        }
    }
    moved
}

/// How tall the transcript's rows are drawn.
fn rows_height(rt: &Runtime<State>) -> f32 {
    rt.presented(&format!("chat-rows-{CHAT}")).expect("the transcript").0[3]
}

/// A turn of `paragraphs` paragraphs, at rest, that ends with a tool call still open and no
/// reply: its steps fold under "needs attention".
fn ends_without_a_reply(paragraphs: usize, reduced: bool) -> Runtime<State> {
    let (mut rt, _clock) = chat(reduced);
    for n in 0..paragraphs {
        narrate(&mut rt, &format!("Paragraph number {n} of what the agent thought out loud.\n\n"));
    }
    tool(&mut rt, "run-last");
    moves_for(&mut rt);
    assert!(body_shown(&rt));
    host(&mut rt, WsEventType::PromptComplete, json!({ "agentId": "agent-1", "sessionId": CHAT, "turnId": "t1", "stopReason": "cancelled" }));
    rt
}

#[test]
fn a_turn_folds_as_fast_however_long_it_is() {
    for paragraphs in [12, 30, 120] {
        let mut rt = ends_without_a_reply(paragraphs, false);
        let open = rows_height(&rt);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        // The host goes on talking: a commit in the middle of the fold.
        rt.invalidate();
        let secs = moves_for(&mut rt);
        assert!(!body_shown(&rt), "the steps folded");
        let moved = open - rows_height(&rt);
        assert!(moved > 300.0, "{paragraphs} paragraphs fold away: {moved}");
        assert!(secs < 0.5, "{moved} points took {secs} s");
        assert!(!rt.frame(0.016), "and the window rests");
    }
}

#[test]
fn a_short_turn_folds_as_gently_as_before() {
    let mut rt = ends_without_a_reply(1, false);
    let open = rows_height(&rt);
    for _ in 0..5 {
        rt.frame(0.016);
    }
    let early = open - rows_height(&rt);
    let secs = moves_for(&mut rt);
    let moved = open - rows_height(&rt);
    assert!((40.0..ui::chat::turn::FAR).contains(&moved), "{moved}");
    assert!((0.1..0.35).contains(&(early / moved)), "it gathers speed: {early} of {moved} points in 80 ms");
    assert!((0.1..0.6).contains(&secs), "{moved} points took {secs} s");
}

#[test]
fn under_reduced_motion_a_long_turn_folds_at_once() {
    let mut rt = ends_without_a_reply(30, true);
    rt.frame(0.0);
    let height = rows_height(&rt);
    assert_eq!(moves_for(&mut rt), 0.0);
    assert_eq!(rows_height(&rt), height);
    assert!(!body_shown(&rt));
}
