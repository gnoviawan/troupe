//! What the agents tray holds (`use-agents-tray.ts`, `useCurrentTurnSubagents`): which runs
//! count, the summary words for every artboard state, the live region, and the timers that tick.

use model::acp;
use serde_json::{Value, json};

use super::agents_tray::{Tray, clock, parent_turn_of, tray};
use super::background::Command;
use super::subagents::{ParentTurn, Status, tool_id};

type Object = model::acp::types::Object;

fn obj(v: Value) -> Object {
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
fn dispatch(id: &str, seq: f64, rec: Value) -> Object {
    let mut record = json!({
        "id": format!("sub-{id}"), "title": format!("Task {id}"), "background": false, "source": "acp-rfd",
        "activity": "running", "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": false, "usage": false },
    });
    for (k, v) in rec.as_object().unwrap() {
        record[k] = v.clone();
    }
    obj(json!({ "toolCallId": id, "title": "Task", "status": "in_progress", "seq": seq, "timestamp": seq * 1000.0, "subagent": record }))
}

fn settled(id: &str, seq: f64, reason: &str) -> Object {
    dispatch(id, seq, json!({ "activity": "idle", "end": { "reason": reason } }))
}

/// A background launch whose call completed at once and whose end nothing reports.
fn background(id: &str, seq: f64) -> Object {
    let mut tool = dispatch(id, seq, json!({ "background": true }));
    tool.insert("status".into(), json!("completed"));
    tool
}

fn state(messages: Vec<model::acp::types::ChatMessage>, tools: Vec<Object>, active: bool) -> acp::State {
    let mut s = acp::State::default();
    let session: model::acp::types::Session = serde_json::from_value(json!({ "id": "c1", "agentId": "agent-1", "cwd": "/w", "status": "active", "activeTurn": active })).expect("session");
    s.sessions.insert("c1".into(), session);
    s.messages.insert("c1".into(), messages);
    s.tool_calls.insert("c1".into(), tools);
    s
}

fn with_commands(mut s: acp::State, commands: Value) -> acp::State {
    s.sessions.get_mut("c1").expect("the chat").background_commands = Some(json!({ "agentId": "agent-1", "revision": 1, "commands": commands }));
    s
}

fn ids(t: &Tray<'_>) -> Vec<String> {
    t.rows.iter().map(|r| tool_id(r.tool)).collect()
}

fn user() -> Vec<model::acp::types::ChatMessage> {
    vec![message("u1", "user", 1.0, json!({}))]
}

#[test]
fn the_tray_counts_this_turns_subagents_then_older_background_ones_still_running() {
    let s = state(
        vec![message("u1", "user", 1.0, json!({})), message("u2", "user", 10.0, json!({}))],
        vec![settled("old", 2.0, "completed"), background("old-bg", 3.0), dispatch("a", 11.0, json!({})), settled("b", 12.0, "failed")],
        true,
    );
    let t = tray(&s, "c1");
    // A background launch of an older turn without live progress no longer runs; one with
    // live progress does, and follows this turn's rows.
    assert_eq!(ids(&t), ["a", "b"]);
    assert_eq!(t.statuses(), [Status::Running, Status::Failed]);

    let mut live = dispatch("live", 3.0, json!({ "background": true, "caps": { "stop": "session-cancel", "transcript": "none", "liveProgress": true, "usage": false } }));
    live.insert("status".into(), json!("completed"));
    let s = state(vec![message("u1", "user", 1.0, json!({})), message("u2", "user", 10.0, json!({}))], vec![live, dispatch("a", 11.0, json!({}))], true);
    let t = tray(&s, "c1");
    assert_eq!(ids(&t), ["a", "live"], "the older running background row comes after this turn's");
    assert_eq!(t.background_running, 1);
}

#[test]
fn the_tray_leaves_when_a_new_turn_starts_with_no_subagents_and_no_commands() {
    let tools = vec![settled("a", 2.0, "completed")];
    let s = state(user(), tools.clone(), false);
    assert_eq!(ids(&tray(&s, "c1")), ["a"], "the ended turn keeps its tray");
    let s = state(vec![message("u1", "user", 1.0, json!({})), message("u2", "user", 5.0, json!({}))], tools, true);
    assert!(tray(&s, "c1").is_empty(), "a newer user turn with no subagents empties it");
    let s = with_commands(state(user(), vec![], false), json!([{ "toolCallId": "k", "title": "Dev", "command": "bun dev", "startedAtMs": 0, "state": "ended", "endedAtMs": 5 }]));
    assert!(!tray(&s, "c1").is_empty(), "an ended command alone keeps the tray until the host drops it");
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
    let s = state(vec![message("u1", "user", 1.0, json!({})), message("up", "user", 5.0, json!({ "blocks": [wake_block()] }))], vec![dispatch("a", 2.0, json!({})), restored], true);
    assert_eq!(ids(&tray(&s, "c1")), ["a"], "a subagent's update to its parent is not a user turn");
}

#[test]
fn a_foreground_dispatch_runs_only_while_its_turn_does() {
    let statuses = |s: acp::State| tray(&s, "c1").statuses();
    assert_eq!(statuses(state(user(), vec![dispatch("a", 2.0, json!({}))], true)), [Status::Running]);
    assert_eq!(statuses(state(user(), vec![dispatch("a", 2.0, json!({}))], false)), [Status::Stopped], "the turn ended without the dispatch's end");
    assert_eq!(statuses(state(user(), vec![background("bg", 2.0)], false)), [Status::Running], "a background launch outlives its turn");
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
    assert_eq!(ids(&tray(&s, "c1")), ["a1"]);
    assert_eq!(tray(&s, "c1").statuses(), [Status::Running], "the steered turn's subagent still runs");
}

/// The summary of a tray of `subagents` and the commands `(running, ended)`.
fn words(subagents: Vec<Object>, running: usize, ended: usize) -> String {
    let command = |n: usize, state: &str| json!({ "toolCallId": format!("{state}-{n}"), "title": "C", "command": "x", "startedAtMs": 1, "state": state, "endedAtMs": 9 });
    let commands: Vec<Value> = (0..running).map(|n| command(n, "running")).chain((0..ended).map(|n| command(n, "ended"))).collect();
    let s = with_commands(state(user(), subagents, true), json!(commands));
    tray(&s, "c1").summary()
}

#[test]
fn the_summary_says_every_artboard_state() {
    let three = || vec![dispatch("a", 2.0, json!({})), dispatch("b", 3.0, json!({})), dispatch("c", 4.0, json!({})), settled("d", 5.0, "completed"), settled("e", 6.0, "failed")];
    assert_eq!(words(three(), 0, 0), "3 working · 1 done · 1 failed", "40 Collapsed, 41 Expanded");
    assert_eq!(words(vec![dispatch("a", 2.0, json!({})), dispatch("b", 3.0, json!({})), dispatch("c", 4.0, json!({}))], 2, 0), "3 agents working · 2 commands running", "42 Agents And Background");
    assert_eq!(words(vec![], 2, 0), "2 commands running", "44 Background Only");
    assert_eq!(words(vec![], 1, 0), "1 command running");
    let mut four_done: Vec<Object> = (0..4).map(|n| settled(&format!("d{n}"), 2.0 + f64::from(n), "completed")).collect();
    four_done.push(settled("s", 9.0, "cancelled"));
    assert_eq!(words(four_done, 0, 0), "4 done · 1 stopped", "43 Settled");
    assert_eq!(words(vec![dispatch("a", 2.0, json!({}))], 1, 0), "1 agent working · 1 command running", "the P5 sheet's words, singular");
    assert_eq!(words(vec![settled("a", 2.0, "completed")], 0, 2), "1 agent done · 2 commands ended", "settled agents with ended commands");
    assert_eq!(words(vec![], 0, 1), "1 command ended");
    assert_eq!(words(vec![dispatch("a", 2.0, json!({}))], 1, 2), "1 agent working · 1 command running", "ended commands are not counted while others run");
}

#[test]
fn running_settled_and_empty_follow_the_rows() {
    let run = state(user(), vec![dispatch("a", 2.0, json!({})), settled("b", 3.0, "completed")], true);
    let t = tray(&run, "c1");
    assert!(t.any_running() && !t.all_settled());
    let done = state(user(), vec![settled("b", 3.0, "completed")], false);
    let t = tray(&done, "c1");
    assert!(!t.any_running() && t.all_settled(), "all rows settled: the avatars dim");
    let cmd = with_commands(state(user(), vec![settled("b", 3.0, "completed")], false), json!([{ "toolCallId": "k", "title": "Dev", "command": "bun dev", "startedAtMs": 1, "state": "running" }]));
    assert!(tray(&cmd, "c1").any_running(), "a running command counts");
    let none = state(user(), vec![], false);
    assert!(tray(&none, "c1").is_empty() && !tray(&none, "c1").all_settled(), "an empty tray is not settled");
}

#[test]
fn the_live_region_says_counts_waits_and_commands() {
    let s = with_commands(state(user(), vec![dispatch("a", 2.0, json!({})), settled("b", 3.0, "completed"), settled("c", 4.0, "failed")], true), json!([]));
    let t = tray(&s, "c1");
    assert_eq!(t.live_status(), "Subagents: 1 working, 1 done, 1 failed");
    assert_eq!(t.waiting_label(), None, "no wait while the turn runs");
    let s = with_commands(state(user(), vec![dispatch("a", 2.0, json!({}))], true), json!([{ "toolCallId": "k", "title": "Dev", "command": "x", "startedAtMs": 1, "state": "running" }, { "toolCallId": "j", "title": "Dev", "command": "x", "startedAtMs": 1, "state": "running" }]));
    assert_eq!(tray(&s, "c1").live_status(), "Subagents: 1 working. 2 commands running in the background");
    let s = with_commands(state(user(), vec![background("bg", 2.0)], false), json!([{ "toolCallId": "k", "title": "Dev", "command": "x", "startedAtMs": 1, "state": "running" }]));
    let t = tray(&s, "c1");
    assert_eq!(t.waiting_label().as_deref(), Some("Waiting on 1 background subagent"));
    assert_eq!(t.live_status(), "Waiting on 1 background subagent. 1 command running in the background");
}

#[test]
fn a_stop_confirm_for_a_subagent_that_settled_or_left_goes_stale() {
    let s = state(user(), vec![dispatch("a", 2.0, json!({})), settled("b", 3.0, "completed")], true);
    let t = tray(&s, "c1");
    assert!(t.stoppable("sub-a"));
    assert!(!t.stoppable("sub-b"), "a settled row cannot stop");
    assert!(!t.stoppable("sub-zz"), "nor one that left");
    let mut no_stop = dispatch("c", 4.0, json!({ "caps": { "stop": null, "transcript": "none", "liveProgress": false, "usage": false } }));
    no_stop.insert("seq".into(), json!(4.0));
    let s = state(user(), vec![no_stop], true);
    assert!(!tray(&s, "c1").stoppable("sub-c"), "Stop shows only for session-cancel");
}

#[test]
fn only_what_runs_ticks_and_the_rows_tick_only_while_shown() {
    let commands = json!([{ "toolCallId": "k", "title": "Dev", "command": "bun dev", "startedAtMs": 40_000, "state": "running" }]);
    let s = with_commands(state(user(), vec![dispatch("a", 2.0, json!({ "startedAt": 10_000.0 })), settled("b", 3.0, "completed")], true), commands);
    assert_eq!(clock(&s, "c1", 52_000.0, true).0, [42, 12], "the running row and the running command tick; the settled row adds none");
    assert_eq!(clock(&s, "c1", 52_000.0, true).1, Some(1000.0));
    assert_eq!(clock(&s, "c1", 52_400.0, true).1, Some(600.0), "the wake lands on the next turnover");
    assert_eq!(clock(&s, "c1", 52_000.0, false).0, [12], "collapsed, only the command's card ticks");
    let idle = state(user(), vec![settled("b", 3.0, "completed")], false);
    assert_eq!(clock(&idle, "c1", 52_000.0, true), (Vec::new(), None), "nothing running, nothing ticks");
}

#[test]
fn an_hour_long_timer_turns_over_once_a_minute_as_its_label_does() {
    let s = state(user(), vec![dispatch("c", 6.0, json!({ "startedAt": 0.0 }))], true);
    let (shown, next) = clock(&s, "c1", 3_600_500.0, true);
    assert_eq!(next, Some(59_500.0), "the next wake lands on 3_660_000 ms, when the label reads 1h 01m");
    for now in [3_601_000.0, 3_630_000.0, 3_659_999.0] {
        assert_eq!(clock(&s, "c1", now, true).0, shown, "no change at {now} while the label reads 1h 00m");
    }
    assert_ne!(clock(&s, "c1", 3_660_000.0, true).0, shown, "the label turns over at 3_660_000 ms");
    assert_eq!(clock(&s, "c1", 3_599_500.0, true).1, Some(500.0), "under an hour it still wakes each second");
}

#[test]
fn a_command_without_a_start_stamp_has_nothing_to_count() {
    let s = with_commands(state(user(), vec![], false), json!([{ "toolCallId": "k", "title": "Dev", "command": "bun dev", "state": "running" }]));
    assert_eq!(clock(&s, "c1", 52_000.0, true), (Vec::new(), None));
    let t = tray(&s, "c1");
    assert_eq!(t.commands, [Command { tool_call_id: "k".into(), title: "Dev".into(), command: Some("bun dev".into()), running: true, started_ms: 0.0, ended_ms: None }]);
}

#[test]
fn a_revealed_card_opens_and_wears_its_ring_until_the_ring_ends() {
    let mut reader = super::Reader::default();
    assert_eq!(reader.ring_of("tool-a", 0.0), None);
    reader.ring_tool("tool-a", 1000.0, false);
    assert!(reader.is_tool_open("tool-a"), "a revealed card opens");
    let first = reader.ring_of("tool-a", 1500.0).expect("ringed");
    assert_eq!(reader.ring_of("tool-b", 1500.0), None, "only that card");
    assert!(reader.ring_due(1500.0).is_some_and(|ms| (ms - 1250.0).abs() < 1e-2), "1.75 s in all");
    assert!(!reader.expire_ring(2700.0), "still there at 1.7 s");
    assert!(reader.expire_ring(2750.0), "gone at 1.75 s");
    assert_eq!(reader.ring_of("tool-a", 2750.0), None);
    reader.ring_tool("tool-a", 5000.0, true);
    assert_ne!(reader.ring_of("tool-a", 5001.0), Some(first), "a second reveal is a new ring");
    assert!(reader.ring_due(5000.0).is_some_and(|ms| (ms - 1200.0).abs() < 1e-2), "1.2 s with no fades when still");
}
