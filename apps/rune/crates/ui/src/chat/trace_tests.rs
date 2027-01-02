//! Notices and compactions stand beside a turn, outside its folded work and its reply.
use model::acp;
use rune::{Cx, El, Env, Runtime};
use serde_json::json;

use super::timeline::{RowKind, rows};
use super::{Lenses, Reader, transcript};
use crate::markdown::Hooks;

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
    /// The events the transcript stepped, by their debug form.
    stepped: Vec<String>,
    edited: Option<(String, String)>,
    retried: usize,
    can_retry: bool,
    /// The chat was launched into a new worktree: its creation card shows.
    worktree: bool,
    /// What the transcript's selection would add, by session.
    selected: Option<(String, super::Selected)>,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let lenses = Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s: &mut S, e| {
            s.stepped.push(format!("{e:?}"));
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
        edit_message: |s: &mut S, session, typed, _| s.edited = Some((session.to_owned(), typed)),
        can_retry: |s: &S, _| s.can_retry,
        retry: |s: &mut S, _| s.retried += 1,
        worktree_card: |s: &S, _, _| s.worktree.then(|| rune::el().key("worktree-card").w_full().h(28.0)),
        select: |s: &mut S, session, selected| s.selected = selected.map(|x| (session.to_owned(), x)),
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

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}
fn texts(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}
fn press(rt: &mut Runtime<S>, key: &str) {
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}
fn present(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn message(id: &str, role: &str, text: &str, seq: f64) -> acp::types::ChatMessage {
    serde_json::from_value(json!({ "id": id, "role": role, "streaming": false, "timestamp": seq, "seq": seq,
        "blocks": [{ "type": "text", "text": text }] })).unwrap()
}

fn tool(id: &str, title: &str, detail: &str, seq: f64) -> acp::types::Object {
    serde_json::from_value(json!({ "toolCallId": id, "title": title, "kind": "other", "status": "completed", "seq": seq, "timestamp": seq,
        "content": [{ "type": "content", "content": { "type": "text", "text": detail } }] })).unwrap()
}

const NOTICE: &str = "troupe-trace:warning:n1";
const COMPACTED: &str = "troupe-trace:compaction:c1";

fn chat() -> (Vec<acp::types::ChatMessage>, Vec<acp::types::Object>) {
    (
        vec![message("u1", "user", "Go", 1.0), message("a1", "agent", "All done.", 5.0)],
        vec![tool(NOTICE, "MCP server failed", "Run /mcp.", 2.0), tool("t1", "Read", "x", 3.0), tool(COMPACTED, "Context compacted", "The summary.", 6.0)],
    )
}

#[test]
fn traces_stand_outside_the_work_and_leave_the_reply_visible() {
    let (messages, tools) = chat();
    let out = rows(&messages, &tools, &[], false);
    let keys: Vec<&str> = out.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, ["u1", "trace:troupe-trace:warning:n1", "activity:u1", "a1", "trace:troupe-trace:compaction:c1"]);
    let RowKind::Activity(a) = &out[2].kind else { panic!("{:?}", out[2]) };
    assert_eq!(a.items.len(), 1);
    let live = rows(&messages, &tools, &[], true);
    assert_eq!((&live[1].kind, &live[2].kind), (&RowKind::Trace(0), &RowKind::Trace(2)));
    let alone = rows(&messages[..1], &tools[2..], &[], false);
    assert_eq!(alone.iter().map(|r| &r.kind).collect::<Vec<_>>(), [&RowKind::User(0), &RowKind::Trace(0)]);
}

#[test]
fn a_notice_shows_its_detail_and_a_compaction_opens_its_summary() {
    let mut s = S::default();
    let (messages, tools) = chat();
    s.acp.messages.insert("c1".into(), messages);
    s.acp.tool_calls.insert("c1".into(), tools);
    let mut rt = Runtime::new(s, view, (800.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shown = texts(&rt);
    for want in ["MCP server failed", "Run /mcp.", "Context compacted"] {
        assert!(shown.iter().any(|t| t == want), "{want}: {shown:?}");
    }
    let summary = format!("trace:{COMPACTED}-summary");
    assert!(!present(&rt, &summary));
    press(&mut rt, &format!("trace:{COMPACTED}-toggle"));
    assert!(present(&rt, &summary));
    assert!(texts(&rt).iter().any(|t| t == "The summary."));
}
