//! Subagent rows and groups (`SubagentRow`, `SubagentGroup`, `subagent-strip.ts`): elapsed
//! time, chips, the detail line, the avatar fallback and the group's fold, drawn in a
//! transcript.

use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::{Value, json};

use super::super::{Lenses, Reader, transcript};
use super::*;
use crate::markdown::Hooks;

fn obj(v: Value) -> model::acp::types::Object {
    serde_json::from_value(v).unwrap()
}

/// A dispatch call `id` with the subagent record `extra` merged over a running one.
fn dispatch(id: &str, extra: Value) -> model::acp::types::Object {
    let mut rec = json!({
        "id": format!("sub-{id}"), "title": format!("Task {id}"), "background": false, "source": "acp-rfd",
        "activity": "running", "caps": { "stop": null, "transcript": "none", "liveProgress": true, "usage": false },
    });
    for (k, v) in extra.as_object().unwrap() {
        rec[k] = v.clone();
    }
    obj(json!({ "toolCallId": id, "title": "Task", "status": "in_progress", "timestamp": 1000.0, "subagent": rec }))
}

fn settled(id: &str, reason: &str, extra: Value) -> model::acp::types::Object {
    let mut more = json!({ "activity": "idle", "end": { "reason": reason } });
    for (k, v) in extra.as_object().unwrap() {
        more[k] = v.clone();
    }
    dispatch(id, more)
}

#[test]
fn elapsed_ticks_while_running_and_reads_the_total_once_settled() {
    let running = dispatch("a", json!({ "startedAt": 10_000.0 }));
    assert_eq!(duration_ms(&running, Status::Running, 52_000.0), Some(42_000.0));
    assert_eq!(super::super::background::elapsed(42_000.0), "42s");
    let done = settled("b", "completed", json!({ "startedAt": 0.0, "endedAt": 185_000.0 }));
    assert_eq!(duration_ms(&done, Status::Done, 1e9), Some(185_000.0));
    assert_eq!(super::super::background::elapsed(185_000.0), "3m 05s");
    let reported = settled("c", "completed", json!({ "usage": { "durationMs": 7_000.0 }, "startedAt": 0.0, "endedAt": 99_000.0 }));
    assert_eq!(duration_ms(&reported, Status::Done, 1e9), Some(7_000.0), "the agent's own total wins");
    let unknown = settled("d", "completed", json!({}));
    assert_eq!(duration_ms(&unknown, Status::Done, 1e9), None, "no stamp, no made-up time");
}

#[test]
fn a_groups_span_runs_from_the_first_start_to_the_last_end() {
    let a = settled("a", "completed", json!({ "startedAt": 1_000.0, "endedAt": 5_000.0 }));
    let b = dispatch("b", json!({ "startedAt": 3_000.0 }));
    let span = span_ms(&[(&a, Status::Done), (&b, Status::Running)], 63_000.0);
    assert_eq!(span, Some(62_000.0));
}

#[test]
fn rows_carry_type_background_and_workspace_chips() {
    let typed = dispatch("a", json!({ "role": "Explore", "background": true }));
    assert_eq!(chips(&typed), vec!["Explore".to_owned(), "background".to_owned()]);
    let purpose = dispatch("b", json!({ "description": "Find the bug" }));
    assert_eq!(chips(&purpose), vec!["Find the bug".to_owned()]);
    assert!(chips(&dispatch("e", json!({ "role": "", "description": "x" }))).is_empty(), "an empty role draws no chip");
    let orchestrated = dispatch(
        "c",
        json!({ "role": "x", "background": true, "agent": { "name": "Codex", "agentId": "codex" }, "workspace": { "mode": "worktree", "branch": "troupe/sub/sub-9f2c1a" } }),
    );
    assert_eq!(chips(&orchestrated), vec!["worktree · troupe/sub/sub-9f2c1a".to_owned()]);
}

#[test]
fn the_detail_line_shows_progress_errors_and_results() {
    let running = dispatch("a", json!({ "agent": { "name": "Codex", "agentId": "codex" }, "model": "gpt-5.5" }));
    let child = obj(json!({ "toolCallId": "k", "parentToolCallId": "a", "kind": "execute", "title": "cargo test", "status": "completed" }));
    let (line, red) = detail(&running, Status::Running, &[&child], false).unwrap();
    assert!(!line.contains("Codex") && !line.contains("gpt-5.5"), "no child agent or model: {line}");
    assert!(line.ends_with(" · 1 tool"), "{line}");
    assert!(!red);

    let mut chatty = dispatch("b", json!({}));
    chatty.insert("subagentMessages".into(), json!([{ "text": "first\nlooking at the parser\n" }, { "text": "follow up", "sender": "parent" }]));
    assert_eq!(detail(&chatty, Status::Running, &[], false), Some(("looking at the parser".to_owned(), false)));

    let failed = settled("c", "failed", json!({ "end": { "reason": "failed", "error": "\nboom happened\nstack" } }));
    assert_eq!(detail(&failed, Status::Failed, &[], false), Some(("boom happened".to_owned(), true)));

    let mut done = settled("d", "completed", json!({}));
    done.insert("content".into(), json!([{ "type": "content", "content": { "type": "text", "text": "All green.\nDetails" } }]));
    assert_eq!(detail(&done, Status::Done, &[], false), Some(("All green.".to_owned(), false)));
    assert_eq!(detail(&settled("e", "completed", json!({})), Status::Done, &[], false), None);
}

#[test]
fn native_subagents_wear_the_chats_agent_then_bot() {
    let native = dispatch("a", json!({}));
    assert_eq!(glyph_of(&native, "claude"), Glyph::Chat("claude"));
    assert_eq!(glyph_of(&native, ""), Glyph::Bot);
    let orchestrated = dispatch("b", json!({ "agent": { "name": "Codex", "agentId": "codex", "configId": "cfg" } }));
    assert_eq!(glyph_of(&orchestrated, "claude"), Glyph::Agent { agent_id: "codex", config_id: Some("cfg"), name: Some("Codex") });
}

#[test]
fn a_group_stays_open_while_live_and_folds_once_all_settle() {
    let mut r = Reader::default();
    assert!(r.is_subagent_group_open("g", true), "open while one runs");
    assert!(!r.is_subagent_group_open("g", false), "a settled group starts folded");
    r.toggle_subagent_group("g", true);
    assert!(!r.is_subagent_group_open("g", true), "the reader folds it while live");
    assert!(!r.is_subagent_group_open("g", false), "and it stays folded when all settle");
    r.toggle_subagent_group("g", false);
    assert!(r.is_subagent_group_open("g", false), "the reader opens a settled group");
    let mut fresh = Reader::default();
    fresh.toggle_subagent_group("h", false);
    assert!(fresh.is_subagent_group_open("h", false));
    fresh.toggle_subagent_group("h", false);
    assert!(fresh.is_subagent_group_open("h", true), "a run starting opens it again");
}

#[test]
fn count_summary_lists_the_non_zero_counts() {
    assert_eq!(count_summary(&[Status::Done, Status::Running, Status::Done, Status::Failed]), "1 working, 2 done, 1 failed");
}

// A transcript: a turn that launched subagents, drawn with the chat's own lenses.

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
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let lenses = Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s: &mut S, e| {
            acp::step(&mut s.acp, e, &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
        },
        stop_subagent: |_: &mut S, _, _| {},
        open_file: |_: &mut S, _, _, _| {},
        agent_glyph: |_, t, agent_id, _, name, size| {
            crate::agent_icon::fallback_view_or_bot(t, crate::agent_icon::AgentIconInput { agent_id: Some(agent_id), name, ..crate::agent_icon::AgentIconInput::default() }, size)
        },
        session_glyph: |_, t, session_id, size| {
            crate::agent_icon::fallback_view(t, crate::agent_icon::AgentIconInput { agent_id: Some(session_id), ..crate::agent_icon::AgentIconInput::default() }, size)
        },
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
        exit_select: |_| {},
    };
    transcript(theme::tokens("termul", true), s, "c1", lenses, Hooks::default())
}

fn message(id: &str, role: &str, seq: f64, text: &str) -> model::acp::types::ChatMessage {
    serde_json::from_value(json!({
        "id": id, "role": role, "streaming": false, "timestamp": seq * 1000.0, "seq": seq,
        "blocks": [{ "type": "text", "text": text }],
    }))
    .unwrap()
}

fn at(mut tool: model::acp::types::Object, seq: f64) -> model::acp::types::Object {
    tool.insert("seq".into(), json!(seq));
    tool.insert("timestamp".into(), json!(seq * 1000.0));
    tool.insert("status".into(), json!("completed"));
    tool
}

/// A finished turn: four settled subagents, with a plain tool call between the second and
/// third dispatch, then the final reply.
fn chat() -> Runtime<S> {
    let mut s = S::default();
    s.acp.messages.insert("c1".into(), vec![message("u", "user", 1.0, "Go"), message("r", "agent", 20.0, "All done.")]);
    let plain = obj(json!({ "toolCallId": "t", "kind": "read", "title": "Read a.rs", "status": "completed", "seq": 4.5, "timestamp": 4500.0 }));
    let span = json!({ "startedAt": 2_000.0, "endedAt": 65_000.0 });
    s.acp.tool_calls.insert(
        "c1".into(),
        vec![
            at(settled("a", "completed", span.clone()), 3.0),
            at(settled("b", "completed", span.clone()), 4.0),
            plain,
            at(settled("c", "failed", span.clone()), 5.0),
            at(settled("d", "completed", json!({ "role": "Explore", "startedAt": 2_000.0, "endedAt": 65_000.0 })), 6.0),
        ],
    );
    let mut rt = Runtime::new(s, view, (800.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn labels(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.label).collect()
}

fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<S>, label: &str) {
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn a_folded_turn_keeps_one_group_across_a_tool_call_and_unfolds_it_on_press() {
    let mut rt = chat();
    let header = "4 subagents: 3 done, 1 failed";
    assert!(labels(&rt).iter().any(|l| l == header), "the folded turn still shows its group: {:?}", labels(&rt));
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "+1"), "three avatars, then +1: {shown:?}");
    assert!(shown.iter().any(|t| t == "1m 03s"), "the group's span: {shown:?}");
    assert!(!labels(&rt).iter().any(|l| l == "Task a"), "a settled group starts folded");

    press(&mut rt, header);
    let after = labels(&rt);
    for row in ["Task a", "Task b", "Task c", "Task d"] {
        assert!(after.iter().any(|l| l == row), "{row} shows once the group opens: {after:?}");
    }
    assert!(texts(&rt).iter().any(|t| t == "Explore"), "the type chip");
}

/// A background launch without live progress: its call completed at once and nothing reports
/// its end.
fn background_launch() -> model::acp::types::Object {
    let mut tool = at(dispatch("bg", json!({ "background": true, "caps": { "stop": null, "transcript": "none", "liveProgress": false, "usage": false }, "startedAt": 2_000.0 })), 3.0);
    tool.insert("status".into(), json!("completed"));
    tool
}

fn with_turns(later_user: bool) -> S {
    let mut s = S::default();
    let mut messages = vec![message("u1", "user", 1.0, "Go"), message("r1", "agent", 4.0, "Launched.")];
    if later_user {
        messages.extend([message("u2", "user", 5.0, "Next"), message("r2", "agent", 6.0, "Sure.")]);
    }
    s.acp.messages.insert("c1".into(), messages);
    s.acp.tool_calls.insert("c1".into(), vec![background_launch()]);
    s
}

#[test]
fn a_background_launch_runs_until_a_newer_user_turn_supersedes_it() {
    let ended = with_turns(false);
    let d = dispatches(&ended.acp, "c1");
    assert_eq!(d.iter().map(|d| d.parent).collect::<Vec<_>>(), [ParentTurn::Ended]);
    assert_eq!(status(d[0].tool, d[0].parent, true), Status::Running, "the latest turn ended: it still runs");
    assert!(clock(&ended.acp, "c1", 10_000.0).1.is_some(), "and its timer ticks");

    let superseded = with_turns(true);
    let d = dispatches(&superseded.acp, "c1");
    assert_eq!(d.iter().map(|d| d.parent).collect::<Vec<_>>(), [ParentTurn::Superseded]);
    assert_eq!(status(d[0].tool, d[0].parent, true), Status::Done, "a newer user turn started: it reads Done");
    assert_eq!(clock(&superseded.acp, "c1", 10_000.0), (Vec::new(), None), "and nothing ticks");

    let mut rt = Runtime::new(superseded, view, (800.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "Done"), "the row reads Done: {shown:?}");
    assert!(!shown.iter().any(|t| t == "Working"), "not Working: {shown:?}");
}

#[test]
fn nothing_runs_once_the_chats_agent_is_gone() {
    let mut s = with_turns(false);
    let session = json!({ "id": "c1", "agentId": "claude", "status": "error", "title": null, "activeTurn": false, "openTurnId": null });
    s.acp.sessions.insert("c1".into(), serde_json::from_value(session).expect("a session"));
    let d = dispatches(&s.acp, "c1");
    assert_eq!(status(d[0].tool, d[0].parent, false), Status::Stopped, "a background launch of a dead agent reads Stopped, not Done");
    assert_eq!(status(&dispatch("live", json!({})), ParentTurn::Active, false), Status::Stopped, "live progress does not outlive the agent");
    assert_eq!(clock(&s.acp, "c1", 10_000.0), (Vec::new(), None), "and nothing ticks");
}

#[test]
fn a_subagent_of_an_agent_without_an_icon_wears_bot() {
    let mut s = with_turns(false);
    let session = json!({ "id": "c1", "agentId": "mystery", "status": "active", "title": null, "activeTurn": false, "openTurnId": null });
    s.acp.sessions.insert("c1".into(), serde_json::from_value(session).expect("a session"));
    let mut rt = Runtime::new(s, view, (800.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shown = texts(&rt);
    assert!(!shown.iter().any(|t| t == "M"), "no letter tile: {shown:?}");
}

/// Turnovers of the session's timers across one second from `from` (epoch ms), read every 10 ms.
fn turnovers(state: &acp::State, from: f64) -> usize {
    let mut last = clock(state, "c1", from).0;
    let mut changes = 0;
    for step in 1..=100 {
        let shown = clock(state, "c1", from + f64::from(step) * 10.0).0;
        if shown != last {
            changes += 1;
            last = shown;
        }
    }
    changes
}

#[test]
fn a_settled_group_earlier_in_a_running_turn_adds_no_turnover() {
    let mut s = S::default();
    // Narration at seq 5 splits the turn: a and b (settled) are one group, c (running) the next.
    s.acp.messages.insert("c1".into(), vec![message("u", "user", 1.0, "Go"), message("n", "agent", 5.0, "Now the router."), message("r", "agent", 20.0, "Waiting.")]);
    s.acp.tool_calls.insert(
        "c1".into(),
        vec![
            at(settled("a", "completed", json!({ "startedAt": 1_300.0, "endedAt": 3_000.0 })), 3.0),
            at(settled("b", "completed", json!({ "startedAt": 1_700.0, "endedAt": 4_000.0 })), 4.0),
            at(dispatch("c", json!({ "startedAt": 6_000.0 })), 6.0),
        ],
    );
    let d = dispatches(&s.acp, "c1");
    assert_eq!(d.iter().map(|d| status(d.tool, d.parent, true)).collect::<Vec<_>>(), [Status::Done, Status::Done, Status::Running]);
    assert_eq!(clock(&s.acp, "c1", 10_000.0).0, [4], "only c's elapsed time ticks");
    assert_eq!(turnovers(&s.acp, 10_050.0), 1, "one turnover a second: the settled group adds none");
    assert_eq!(clock(&s.acp, "c1", 10_050.0).1, Some(950.0), "the wake follows c alone");
}

#[test]
fn an_hour_long_timer_turns_over_once_a_minute_as_its_label_does() {
    let mut s = S::default();
    s.acp.messages.insert("c1".into(), vec![message("u", "user", 1.0, "Go"), message("r", "agent", 20.0, "Waiting.")]);
    s.acp.tool_calls.insert("c1".into(), vec![at(dispatch("c", json!({ "startedAt": 0.0 })), 6.0)]);
    assert_eq!(crate::chat::background::elapsed(3_600_500.0), "1h 00m");
    let (shown, next) = clock(&s.acp, "c1", 3_600_500.0);
    assert_eq!(next, Some(59_500.0), "the next wake lands on 3_660_000 ms, when the label reads 1h 01m");
    for now in [3_601_000.0, 3_630_000.0, 3_659_999.0] {
        assert_eq!(clock(&s.acp, "c1", now).0, shown, "no change at {now} while the label reads 1h 00m");
    }
    assert_ne!(clock(&s.acp, "c1", 3_660_000.0).0, shown, "the label turns over at 3_660_000 ms");
    assert_eq!(clock(&s.acp, "c1", 3_599_500.0).1, Some(500.0), "under an hour it still wakes each second");
}

#[test]
fn a_settled_group_opened_by_hand_folds_after_it_runs_and_settles_again() {
    let mut r = Reader::default();
    r.toggle_subagent_group("g", false);
    assert!(r.is_subagent_group_open("g", false), "the reader opens a settled group");
    assert!(r.is_subagent_group_open("g", true), "a dispatch joins: open while it runs");
    assert!(!r.is_subagent_group_open("g", false), "all settle again: it folds, the old pick forgotten");
    r.toggle_subagent_group("g", false);
    assert!(r.is_subagent_group_open("g", false), "a pick made after the change still holds");
}

fn find(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
}

const GROUP: &str = "subagent-group-c1-a";
const HEADER: &str = "4 subagents: 3 done, 1 failed";

#[test]
fn the_groups_chevron_turns_its_list_folds_on_the_tween_and_it_dims_once_folded() {
    let mut rt = chat();
    assert!((find(&rt, GROUP).expect("the group").opacity - DIMMED).abs() < 1e-3, "a folded, settled group is dimmed");
    press(&mut rt, HEADER);
    assert!((find(&rt, GROUP).expect("the group").opacity - 1.0).abs() < 1e-3, "an open group is not dimmed");
    assert!(find(&rt, &format!("{GROUP}-body")).is_some_and(|e| !e.exiting), "the list shows");

    // Fold it again and watch the first frames.
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some(HEADER)).expect("the header");
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let body = find(&rt, &format!("{GROUP}-body")).expect("the list is still leaving");
    assert!(body.exiting, "the list leaves on the fold tween, not at once");
    let chevron = rt.presented_pose(&format!("{GROUP}-chevron")).expect("the chevron");
    assert!(chevron.moving(), "the chevron turns over time");
    assert!(chevron.rotation().abs() < 1e-6, "its glyph turns, not a layer: {}", chevron.rotation());
    let mid = find(&rt, GROUP).expect("the group").opacity;
    assert!(mid > DIMMED + 1e-3 && mid < 1.0 - 1e-3, "the dim fades in (transition-opacity): {mid}");

    settle(&mut rt);
    assert!(find(&rt, &format!("{GROUP}-body")).is_none(), "the list has gone");
    assert!((find(&rt, GROUP).expect("the group").opacity - DIMMED).abs() < 1e-3, "and the group dims again");
}

#[test]
fn reduced_motion_folds_the_group_at_once() {
    crate::base::shimmer_text::sync_reduced_motion(true);
    let mut rt = chat();
    press(&mut rt, HEADER);
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some(HEADER)).expect("the header");
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    let gone = find(&rt, &format!("{GROUP}-body")).is_none();
    let dim = find(&rt, GROUP).expect("the group").opacity;
    crate::base::shimmer_text::sync_reduced_motion(false);
    assert!(gone, "the list leaves at once");
    assert!((dim - DIMMED).abs() < 1e-3, "and the dim lands at once: {dim}");
}

#[test]
fn a_row_under_36rem_hides_its_chips_and_status_word() {
    let mut wide = chat();
    press(&mut wide, HEADER);
    let shown = texts(&wide);
    assert!(shown.iter().any(|t| t == "Explore") && shown.iter().any(|t| t == "Done"), "a wide row shows its chip and word: {shown:?}");

    let mut narrow = chat();
    narrow.set_viewport((500.0, 900.0), 1.0);
    settle(&mut narrow);
    press(&mut narrow, HEADER);
    let shown = texts(&narrow);
    assert!(labels(&narrow).iter().any(|l| l == "Task d"), "the row still shows");
    assert!(!shown.iter().any(|t| t == "Explore"), "no chip: {shown:?}");
    assert!(!shown.iter().any(|t| t == "Done" || t == "Failed"), "the status keeps only its icon: {shown:?}");
}

#[test]
fn the_row_whose_panel_is_open_wears_the_keycap() {
    let mut rt = chat();
    press(&mut rt, HEADER);
    let siblings: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
    rt.update(|s, _| s.reader.open_subagent("c1", "d", &siblings));
    settle(&mut rt);
    let t = theme::tokens("termul", true);
    let fill = |label: &str| rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some(label)).expect(label).fill;
    assert_eq!(fill("Task d"), t.colors.keycap_fill, "the open row is selected");
    assert_ne!(fill("Task a"), t.colors.keycap_fill, "its siblings are not");
}

#[test]
fn a_running_subagent_spins_its_status_and_avatar_mark() {
    let mut rt = Runtime::new(with_turns(false), view, (800.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    let loops = rt.elements().into_iter().filter(|e| !e.exiting && e.loop_phase.is_some()).count();
    assert!(loops >= 2, "the status spinner and the avatar's mark turn: {loops}");
}
