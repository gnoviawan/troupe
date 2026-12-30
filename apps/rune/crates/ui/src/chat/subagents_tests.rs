//! Subagent records (`subagent-strip.ts`): status, elapsed time, chips, the detail line, the
//! avatar fallback, and that a dispatch the agents tray lists draws nothing in the transcript.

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

    let heredoc = obj(json!({ "toolCallId": "k", "parentToolCallId": "a", "kind": "execute", "status": "in_progress", "rawInput": { "command": "cat <<'EOF'\n  {\r\n\t\"a\": 1\n  }\nEOF" } }));
    assert_eq!(detail(&running, Status::Running, &[&heredoc], false), Some(("Running cat <<'EOF' { \"a\": 1 } EOF · 1 tool".to_owned(), false)), "a command of many lines reads as one");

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
        chat_scope: |_, _| None,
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

    let superseded = with_turns(true);
    let d = dispatches(&superseded.acp, "c1");
    assert_eq!(d.iter().map(|d| d.parent).collect::<Vec<_>>(), [ParentTurn::Superseded]);
    assert_eq!(status(d[0].tool, d[0].parent, true), Status::Done, "a newer user turn started: it reads Done");
}

#[test]
fn nothing_runs_once_the_chats_agent_is_gone() {
    let mut s = with_turns(false);
    let session = json!({ "id": "c1", "agentId": "claude", "status": "error", "title": null, "activeTurn": false, "openTurnId": null });
    s.acp.sessions.insert("c1".into(), serde_json::from_value(session).expect("a session"));
    let d = dispatches(&s.acp, "c1");
    assert_eq!(status(d[0].tool, d[0].parent, false), Status::Stopped, "a background launch of a dead agent reads Stopped, not Done");
    assert_eq!(status(&dispatch("live", json!({})), ParentTurn::Active, false), Status::Stopped, "live progress does not outlive the agent");
}

fn find(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
}

const GROUP: &str = "subagent-group-c1-a";
const HEADER: &str = "4 subagents: 3 done, 1 failed";


#[test]
fn a_dispatch_the_tray_lists_draws_nothing_in_the_transcript_folded_or_open() {
    let mut rt = chat();
    let shown = labels(&rt);
    assert!(!shown.iter().any(|l| l.contains("subagents:") || l.starts_with("Task ")), "no group and no row in a folded turn: {shown:?}");
    let header = shown.iter().find(|l| l.starts_with("Worked")).cloned().expect("the turn's header");
    press(&mut rt, &header);
    let after = labels(&rt);
    assert!(!after.iter().any(|l| l.contains("subagents:") || l.starts_with("Task ")), "nor in an open one: {after:?}");
    assert!(after.iter().any(|l| l == "Read 1 file"), "the plain tool call between them still shows as a work run: {after:?}");
}

#[test]
fn dispatches_the_tray_lists_are_no_step_and_a_group_the_transcript_lists_is_one() {
    let items = [super::super::Item::Tool(0), super::super::Item::Tool(1)];
    let rows = super::super::rows::units(&items, |_| true, |_| false);
    assert!(rows.is_empty(), "dispatches in the tray are not steps: {rows:?}");
    assert_eq!(super::super::rows::units(&items, |_| true, |_| true).len(), 1, "one line, however many it holds");
}

#[test]
fn the_detail_line_names_no_child_agent_and_adds_tokens_and_a_stopping_view() {
    let running = dispatch("a", json!({ "agent": { "name": "Codex", "agentId": "codex" }, "model": "gpt-5.5", "usage": { "toolUses": 14, "totalTokens": 48_200 } }));
    let mut chatty = running.clone();
    chatty.insert("subagentMessages".into(), json!([{ "text": "Read ChatInputBar.tsx" }]));
    assert_eq!(detail(&chatty, Status::Running, &[], false), Some(("Read ChatInputBar.tsx · 14 tools · 48.2k tok".to_owned(), false)), "no `Codex · gpt-5.5`");
    assert_eq!(detail(&chatty, Status::Running, &[], true), Some(("14 tools · 48.2k tok".to_owned(), false)), "stopping drops the progress and keeps the counts");
    assert_eq!(format_tokens(842.0), "842 tok");
    assert_eq!(format_tokens(37_800.0), "37.8k tok");
    assert_eq!(format_tokens(1_200_000.0), "1.2M tok");
    assert_eq!(format_tokens(2_000.0), "2k tok");
}
