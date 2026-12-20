//! The status rail's Subagents segment (`SubagentsChip`, `useCurrentTurnSubagents`,
//! `SubagentRowStop`): which runs count, the counts and marks, the words it says, and the phone
//! Stop that asks first.

use std::rc::Rc;

use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::{Value, json};

use super::super::{Lenses, Reader};
use super::*;

fn obj(v: Value) -> model::acp::types::Object {
    serde_json::from_value(v).unwrap()
}

fn message(id: &str, role: &str, seq: f64, extra: Value) -> model::acp::types::ChatMessage {
    let mut m = json!({ "id": id, "role": role, "streaming": false, "timestamp": seq * 1000.0, "seq": seq, "blocks": [] });
    for (k, v) in extra.as_object().unwrap() {
        m[k] = v.clone();
    }
    serde_json::from_value(m).unwrap()
}

/// A dispatch `id` at `seq` whose record is `rec` merged over a foreground running one.
fn dispatch(id: &str, seq: f64, rec: Value) -> model::acp::types::Object {
    let mut record = json!({
        "id": format!("sub-{id}"), "title": format!("Task {id}"), "background": false, "source": "acp-rfd",
        "activity": "running", "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false },
    });
    for (k, v) in rec.as_object().unwrap() {
        record[k] = v.clone();
    }
    obj(json!({ "toolCallId": id, "title": "Task", "status": "in_progress", "seq": seq, "timestamp": seq * 1000.0, "subagent": record }))
}

fn settled(id: &str, seq: f64, reason: &str) -> model::acp::types::Object {
    dispatch(id, seq, json!({ "activity": "idle", "end": { "reason": reason } }))
}

/// A background launch whose call completed at once and whose end nothing reports.
fn background(id: &str, seq: f64) -> model::acp::types::Object {
    let mut tool = dispatch(id, seq, json!({ "background": true }));
    tool.insert("status".into(), json!("completed"));
    tool
}

fn state(messages: Vec<model::acp::types::ChatMessage>, tools: Vec<model::acp::types::Object>, active: bool) -> acp::State {
    let mut s = acp::State::default();
    let session: model::acp::types::Session =
        serde_json::from_value(json!({ "id": "c1", "agentId": "agent-1", "cwd": "/w", "status": "active", "activeTurn": active })).unwrap_or_else(|e| panic!("session: {e}"));
    s.sessions.insert("c1".into(), session);
    s.messages.insert("c1".into(), messages);
    s.tool_calls.insert("c1".into(), tools);
    s
}

fn ids(p: &Pill<'_>) -> Vec<String> {
    p.rows.iter().map(|r| tool_id(r.tool)).collect()
}

#[test]
fn the_pill_counts_this_turns_subagents_then_older_background_ones_still_running() {
    let s = state(
        vec![message("u1", "user", 1.0, json!({})), message("u2", "user", 10.0, json!({}))],
        vec![settled("old", 2.0, "completed"), background("old-bg", 3.0), dispatch("a", 11.0, json!({})), settled("b", 12.0, "failed")],
        true,
    );
    let p = pill(&s, "c1");
    // A background launch of an older turn without live progress no longer runs; one with
    // live progress does, and follows this turn's rows.
    assert_eq!(ids(&p), ["a", "b"]);
    assert_eq!(p.statuses(), [Status::Running, Status::Failed]);

    let mut live = dispatch("live", 3.0, json!({ "background": true, "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": true, "usage": false } }));
    live.insert("status".into(), json!("completed"));
    let s = state(vec![message("u1", "user", 1.0, json!({})), message("u2", "user", 10.0, json!({}))], vec![live, dispatch("a", 11.0, json!({}))], true);
    let p = pill(&s, "c1");
    assert_eq!(ids(&p), ["a", "live"], "the older running background row comes after this turn's");
    assert_eq!(p.background_running, 1);
}

#[test]
fn the_pill_leaves_when_a_new_turn_starts_with_no_subagents() {
    let tools = vec![settled("a", 2.0, "completed")];
    let s = state(vec![message("u1", "user", 1.0, json!({}))], tools.clone(), false);
    assert_eq!(ids(&pill(&s, "c1")), ["a"], "the ended turn keeps its pill");
    let s = state(vec![message("u1", "user", 1.0, json!({})), message("u2", "user", 5.0, json!({}))], tools, true);
    assert!(pill(&s, "c1").rows.is_empty(), "a newer user turn with no subagents empties it");
}

/// The host's wake prompt text block: the payload rides on its `_meta`, not on the message.
fn wake_block() -> Value {
    let item = json!({ "kind": "settled", "runId": "sub-a", "title": "Task a", "agentName": "Codex", "state": "completed" });
    json!({ "type": "text", "text": "Subagent finished", "_meta": { "troupe.dev/subagentUpdate": { "version": 1, "items": [item] } } })
}

#[test]
fn a_subagent_update_or_a_restored_summary_neither_splits_nor_counts() {
    let mut restored = settled("r", 3.0, "completed");
    restored.insert("restoredSummary".into(), json!(true));
    let s = state(
        vec![message("u1", "user", 1.0, json!({})), message("up", "user", 5.0, json!({ "blocks": [wake_block()] }))],
        vec![dispatch("a", 2.0, json!({})), restored],
        true,
    );
    assert_eq!(ids(&pill(&s, "c1")), ["a"], "a subagent's update to its parent is not a user turn");
}

#[test]
fn a_foreground_dispatch_runs_only_while_its_turn_does() {
    let msgs = || vec![message("u1", "user", 1.0, json!({}))];
    let running = pill_statuses(state(msgs(), vec![dispatch("a", 2.0, json!({}))], true));
    assert_eq!(running, [Status::Running]);
    let lost = pill_statuses(state(msgs(), vec![dispatch("a", 2.0, json!({}))], false));
    assert_eq!(lost, [Status::Stopped], "the turn ended without the dispatch's end");
    let bg = pill_statuses(state(msgs(), vec![background("bg", 2.0)], false));
    assert_eq!(bg, [Status::Running], "a background launch outlives its turn");
}

fn pill_statuses(s: acp::State) -> Vec<Status> {
    pill(&s, "c1").statuses()
}

#[test]
fn the_segment_says_its_counts_marks_and_waits() {
    let msgs = || vec![message("u1", "user", 1.0, json!({}))];
    let s = state(msgs(), vec![dispatch("a", 2.0, json!({})), settled("b", 3.0, "completed"), settled("c", 4.0, "failed")], true);
    let p = pill(&s, "c1");
    assert_eq!(p.summary(), "1 working, 1 done, 1 failed");
    assert_eq!(p.label(), "Subagents: 1 working, 1 done, 1 failed");
    assert_eq!(p.mark(), Some(Mark::Spinner), "the spinner while one runs");
    assert_eq!(p.waiting_label(), None, "no wait while the turn runs");
    assert_eq!(live_status(&p, 0), "Subagents: 1 working, 1 done, 1 failed");
    assert_eq!(live_status(&p, 2), "Subagents: 1 working, 1 done, 1 failed. 2 commands running in the background");

    let s = state(msgs(), vec![settled("b", 3.0, "completed"), settled("c", 4.0, "failed")], false);
    assert_eq!(pill(&s, "c1").mark(), Some(Mark::Failed), "then the failed mark");
    let s = state(msgs(), vec![settled("b", 3.0, "completed")], false);
    assert_eq!(pill(&s, "c1").mark(), None);

    let s = state(msgs(), vec![background("bg", 2.0)], false);
    let p = pill(&s, "c1");
    assert_eq!(p.waiting_label().as_deref(), Some("Waiting on 1 background subagent"));
    assert_eq!(p.label(), "Subagents: 1 working; waiting on 1 background subagent");
    assert_eq!(live_status(&p, 1), "Waiting on 1 background subagent. 1 command running in the background");
}

// The segment drawn on its own, with the chat's lenses.

struct NoIds;

impl model::Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::new()
    }
}

#[derive(Default)]
struct S {
    acp: acp::State,
    reader: Reader,
    open: bool,
    phone: bool,
    ask: Option<StopAsk>,
    stopped: Vec<(String, String)>,
}

fn lenses() -> Lenses<S> {
    Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s: &mut S, e| {
            acp::step(&mut s.acp, e, &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        },
        stop_subagent: |s: &mut S, session, id| s.stopped.push((session, id)),
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, t, _, _, _, size| crate::agent_icon::bot(t, size),
        session_glyph: |_, t, _, size| crate::agent_icon::bot(t, size),
        edit_message: |_: &mut S, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_: &mut S, _| {},
        worktree_card: |_, _, _| None,
        select: |_: &mut S, _, _| {},
        note_flash: |_, _| None,
        note_marks: |_, _| Default::default(),
        message_sheet: |_, _, _| {},
        keeps_notes: |_, _| false,
        has_selection: |_, _| false,
        save_selection: |_, _| false,
        chat_scope: |_, _| None,
        exit_select: |_| {},
    }
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let p = pill(&s.acp, "c1");
    let spec = Spec { key: "pill".into(), session: "c1", pill: &p, open: s.open, phone: s.phone, asking: s.ask.as_ref() };
    let actions = Actions { open: Rc::new(|s: &mut S, open| s.open = open), ask: Rc::new(|s: &mut S, ask| s.ask = ask) };
    let mut layer = Vec::new();
    let chip = segment(t, s, spec, lenses(), actions, &mut layer);
    rune::col().w_full().h_full().items_end().child(rune::col().w(72.0).child(chip)).children(layer)
}

fn runtime(phone: bool) -> Runtime<S> {
    let tools = vec![dispatch("a", 2.0, json!({})), settled("b", 3.0, "completed")];
    let s = S { acp: state(vec![message("u1", "user", 1.0, json!({}))], tools, true), phone, ..S::default() };
    let size = if phone { (390.0, 844.0) } else { (1000.0, 700.0) };
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn find(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let e = find(rt, key).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_segment_opens_its_list_and_a_row_closes_it_and_opens_the_panel() {
    let mut rt = runtime(false);
    let seg = find(&rt, "pill-segment").expect("the segment");
    assert_eq!(seg.label.as_deref(), Some("Subagents: 1 working, 1 done"));
    assert_eq!(seg.rect[3], 28.0, "a 28-point desktop segment");
    assert!(find(&rt, "pill-stop-a").is_none(), "no row Stop before the list opens");
    tap(&mut rt, "pill-segment");
    assert!(rt.state.open);
    assert!(find(&rt, "subagent-row-a").is_some() && find(&rt, "subagent-row-b").is_some());
    assert!(find(&rt, "pill-stop-a").is_none(), "the desktop list has no row Stop; the panel has it");
    tap(&mut rt, "subagent-row-a");
    assert!(!rt.state.open, "a row closes the popover");
    assert_eq!(rt.state.reader.subagent_panel("c1"), Some("a"), "and opens the subagent's panel");
}

#[test]
fn the_phone_rows_stop_asks_before_it_stops() {
    let mut rt = runtime(true);
    assert_eq!(find(&rt, "pill-segment").expect("the segment").rect[3], 44.0, "a 44-point phone target");
    tap(&mut rt, "pill-segment");
    let stop = find(&rt, "pill-stop-a").expect("a running row with a stop gets one");
    assert_eq!(stop.label.as_deref(), Some("Stop Task a"));
    assert_eq!((stop.rect[2], stop.rect[3]), (44.0, 44.0));
    assert!(find(&rt, "pill-stop-b").is_none(), "a settled row has none");
    tap(&mut rt, "pill-stop-a");
    assert!(rt.state.stopped.is_empty(), "the tap only asks");
    assert_eq!(rt.state.ask, Some(StopAsk { session: "c1".into(), subagent_id: "sub-a".into() }));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Stop agent?")));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Its work so far is kept.")));
    tap(&mut rt, "cancel");
    assert_eq!(rt.state.ask, None);
    assert!(rt.state.stopped.is_empty(), "Cancel stops nothing");
    tap(&mut rt, "pill-stop-a");
    tap(&mut rt, "confirm");
    assert_eq!(rt.state.stopped, [("c1".to_owned(), "sub-a".to_owned())]);
    assert_eq!(rt.state.ask, None);
}

#[test]
fn a_stop_confirm_for_a_subagent_that_settled_goes_away() {
    let mut rt = runtime(true);
    tap(&mut rt, "pill-segment");
    tap(&mut rt, "pill-stop-a");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Stop agent?")));
    rt.update_if(|s, _| {
        let tools = s.acp.tool_calls.get_mut("c1").unwrap();
        tools[0] = settled("a", 2.0, "completed");
        true
    });
    settle(&mut rt);
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Stop agent?")), "no Stop for a finished subagent");
    let p = pill(&rt.state.acp, "c1");
    assert!(!p.stoppable("sub-a") && !p.stoppable("sub-zz"));
}

#[test]
fn a_steer_into_the_turn_keeps_its_subagents_in_the_turn() {
    let s = state(
        vec![message("u1", "user", 1.0, json!({})), message("s1", "user", 5.0, json!({ "steered": true }))],
        vec![dispatch("a1", 2.0, json!({}))],
        true,
    );
    let tool = &s.tool_calls["c1"][0];
    assert_eq!(parent_turn_of(&s, "c1", tool), ParentTurn::Active, "a steer is not a new turn");
    assert_eq!(ids(&pill(&s, "c1")), ["a1"]);
}
