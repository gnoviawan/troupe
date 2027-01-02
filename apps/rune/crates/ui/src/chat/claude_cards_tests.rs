//! What Claude Agent ACP's requests and tool calls draw: an MCP tool's arguments, the plan of
//! `ExitPlanMode`, and diffs that start at their hunk's line.

use std::rc::Rc;

use model::acp;
use model::acp::approvals::PendingPermission;
use model::acp::asking::AskingChild;
use model::acp::types::Object;
use rune::{Cx, El, ElementInfo, Env, Runtime, col};
use serde_json::{Value, json};

use crate::chat::approvals::{Asking, permission_prompt};
use crate::chat::picture::Pictures;
use crate::chat::tool_call::{Actions, Shown, card, describe};
use crate::chat::{Lenses, Reader};

enum Drawn {
    Request(PendingPermission),
    Tool(Object),
}

struct S {
    acp: acp::State,
    reader: Reader,
    drawn: Drawn,
    phone: bool,
    asking: bool,
    width: f32,
    seen: Vec<String>,
}

fn lenses() -> Lenses<S> {
    Lenses {
        acp: |s: &S| &s.acp,
        reader: |s: &S| &s.reader,
        reader_mut: |s: &mut S| &mut s.reader,
        step: |s, event| {
            if let acp::Event::RespondPermission(request, option) = event {
                s.seen.push(format!("{request}:{}", option.unwrap_or_default()));
            }
        },
        stop_subagent: |_, _, _| {},
        open_file: |s, session, _, path| s.seen.push(format!("{session}:{path}")),
        agent_glyph: |_, t, _, _, _, size| crate::agent_icon::bot(t, size),
        session_glyph: |_, t, _, size| crate::agent_icon::bot(t, size),
        edit_message: |_, _, _, _| {},
        can_retry: |_, _| false,
        retry: |_, _| {},
        worktree_card: |_, _, _| None,
        select: |_, _, _| {},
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

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let body = match &s.drawn {
        Drawn::Request(p) => {
            let child = AskingChild { name: "Claude".into(), agent_id: "c".into(), config_id: None, title: "Port the fold".into(), worktree: false };
            let asking = s.asking.then(|| Asking { child: &child, glyph: crate::agent_icon::bot(t, 14.0) });
            permission_prompt(t, p, asking, s.phone, lenses(), None)
        }
        Drawn::Tool(tool) => {
            let expanded = |_| true;
            let shown = Shown {
                open: true,
                expanded: &expanded,
                duration_ms: None,
                background: None,
                now: 0.0,
                pictures: Pictures { images: None, open: None, again: None, clips: None, phone: s.phone },
                mcp_server: None,
                mcp_image: None,
                ring: None,
            };
            let actions = Actions {
                toggle: Box::new(|_: &mut S| {}),
                expand_diff: Rc::new(|_, _| {}),
                open_file: Some(Rc::new(|s: &mut S, path, line| s.seen.push(format!("{path}:{line:?}")))),
            };
            card(t, "tool", tool, shown, actions)
        }
    };
    col().w_full().items_start().child(col().key("pane").w(s.width).child(body))
}

fn draw(drawn: Drawn, width: f32, phone: bool, asking: bool) -> Runtime<S> {
    let s = S { acp: acp::State::default(), reader: Reader::default(), drawn, phone, asking, width, seen: Vec::new() };
    let mut rt = Runtime::new(s, view, (width.max(400.0), 1000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn request(call: Value, options: Value) -> Drawn {
    Drawn::Request(serde_json::from_value(json!({ "requestId": "p", "agentId": "a", "sessionId": "s", "options": options, "toolCall": call })).expect("a request"))
}

fn yes_no() -> Value {
    json!([{ "optionId": "allow-once", "name": "Yes", "kind": "allow_once" }, { "optionId": "reject", "name": "No", "kind": "reject_once" }])
}

fn ask(call: Value) -> Runtime<S> {
    draw(request(call, yes_no()), 768.0, false, false)
}

fn obj(v: Value) -> Object {
    serde_json::from_value(v).expect("a tool call")
}

fn all(rt: &Runtime<S>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn find(rt: &Runtime<S>, key: &str) -> Option<ElementInfo> {
    all(rt).into_iter().find(|e| e.key.as_deref() == Some(key))
}

fn at(rt: &Runtime<S>, key: &str) -> ElementInfo {
    find(rt, key).unwrap_or_else(|| panic!("{key} is drawn"))
}

fn texts(rt: &Runtime<S>) -> Vec<String> {
    all(rt).into_iter().filter_map(|e| e.text).collect()
}

fn says(rt: &Runtime<S>, words: &str) -> bool {
    texts(rt).iter().any(|t| t == words)
}

fn mentions(rt: &Runtime<S>, words: &str) -> bool {
    texts(rt).iter().any(|t| t.contains(words))
}

fn tap(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.032);
    rt.settle_all();
    rt.frame(0.048);
}

fn words(text: &str) -> Value {
    json!({ "type": "content", "content": { "type": "text", "text": text } })
}

// F20

fn mcp(input: Value) -> Value {
    json!({ "toolCallId": "t", "title": "db: execute_sql", "kind": "other", "status": "pending", "content": [], "rawInput": input })
}

#[test]
fn an_mcp_request_shows_its_arguments_as_indented_json() {
    let rt = ask(mcp(json!({ "sql": "drop table users", "dry": false })));
    at(&rt, "permission-arguments");
    assert!(says(&rt, "{\n  \"sql\": \"drop table users\",\n  \"dry\": false\n}") || says(&rt, "{\n  \"dry\": false,\n  \"sql\": \"drop table users\"\n}"), "{:?}", texts(&rt));
}

#[test]
fn long_arguments_are_cut_and_stay_in_a_narrow_card() {
    let rt = draw(request(mcp(json!({ "body": "x".repeat(5000) })), yes_no()), 300.0, false, false);
    let shown = texts(&rt).into_iter().find(|t| t.contains("\"body\"")).expect("the arguments");
    assert!(shown.chars().count() <= 2001 && shown.ends_with('…'), "{} chars", shown.chars().count());
    assert!(at(&rt, "permission-arguments").rect[3] <= 200.5);
}

#[test]
fn arguments_stay_out_beside_a_command_or_an_explanation() {
    let rt = ask(mcp(json!({ "command": "ls", "cwd": "/w" })));
    assert!(find(&rt, "permission-arguments").is_none());
    let mut call = mcp(json!({ "host": "example.com" }));
    call["content"] = json!([words("```json\n{\"host\": \"example.com\"}\n```")]);
    let rt = ask(call);
    at(&rt, "permission-detail");
    assert!(find(&rt, "permission-arguments").is_none());
}

#[test]
fn empty_and_redundant_arguments_stay_out() {
    for call in [
        mcp(json!({})),
        mcp(json!([])),
        mcp(Value::Null),
        mcp(json!("  ")),
        mcp(json!({ "cursor": null, "filter": "" })),
        json!({ "title": "Search \"rune ui\"", "kind": "fetch", "rawInput": { "query": "rune ui" } }),
        json!({ "title": "Load skill: review", "kind": "other", "rawInput": { "skill": "review" } }),
        json!({ "title": "Read src/a.rs", "kind": "read", "rawInput": { "file_path": "/w/src/a.rs" }, "locations": [{ "path": "/w/src/a.rs", "line": 1 }] }),
        json!({ "title": "Edit a.rs", "kind": "edit", "rawInput": { "file_path": "/w/a.rs", "old_string": "a", "new_string": "b" },
            "content": [{ "type": "diff", "path": "/w/a.rs", "oldText": "a", "newText": "b" }] }),
    ] {
        let rt = ask(call.clone());
        assert!(find(&rt, "permission-arguments").is_none(), "{call}");
    }
    // One argument the title does not say is enough to show them all.
    let rt = ask(json!({ "title": "Search \"rune ui\"", "kind": "fetch", "rawInput": { "query": "rune ui", "allowed_domains": ["a.dev"] } }));
    at(&rt, "permission-arguments");
    // A short value inside a longer word of the title says nothing.
    at(&ask(mcp(json!({ "mode": "s" }))), "permission-arguments");
}

// F21

fn plan_options() -> Value {
    json!([
        { "optionId": "exit-plan-default", "name": "Yes, manually approve edits", "kind": "allow_once" },
        { "optionId": "exit-plan-auto", "name": "Yes, and use auto mode", "kind": "allow_always" },
        { "optionId": "exit-plan-bypass", "name": "Yes, and bypass permissions", "kind": "allow_always" },
        { "optionId": "reject", "name": "No, keep planning", "kind": "reject_once" },
    ])
}

const PLAN_IDS: [&str; 4] = ["exit-plan-default", "exit-plan-auto", "exit-plan-bypass", "reject"];

fn long_plan() -> String {
    format!("# Ship the fold\n\n{}\n\nThe very last step", "Fold the composer when it is idle.\n\n".repeat(100))
}

fn exit_plan(plan: &str) -> Value {
    json!({ "toolCallId": "t", "title": "Approve Plan", "kind": "switch_mode", "status": "pending", "content": [words(plan)], "rawInput": { "plan": plan } })
}

#[test]
fn an_exit_plan_request_shows_the_whole_plan_as_markdown() {
    let rt = draw(request(exit_plan(&long_plan()), plan_options()), 768.0, false, false);
    at(&rt, "plan-review-body");
    assert!(find(&rt, "permission-detail").is_none(), "no mono box");
    assert!(find(&rt, "plan-review-feedback").is_none(), "a permission answer carries no feedback");
    assert!(says(&rt, "Ship the fold"), "{:?}", &texts(&rt)[..4]);
    assert!(says(&rt, "The very last step"), "past 2000 characters");
}

#[test]
fn every_exit_plan_option_answers_with_its_own_id() {
    for id in PLAN_IDS {
        let mut rt = draw(request(exit_plan("# Plan"), plan_options()), 768.0, false, false);
        tap(&mut rt, &format!("permission-option-{id}"));
        assert_eq!(rt.state.seen, [format!("p:{id}")]);
    }
    let mut early = draw(request(exit_plan("# Plan"), plan_options()), 360.0, true, false);
    early.state.reader.picks.stamp_shown(&["p".to_owned()], crate::chat::subagents::now_ms());
    let (x, y) = early.find("permission-option-reject").expect("drawn");
    early.pointer_down(x, y);
    early.pointer_up(x, y);
    assert!(early.state.seen.is_empty(), "the phone's tap guard holds");
}

#[test]
fn the_plan_comes_from_the_input_or_the_content() {
    let only_input = json!({ "toolCallId": "t", "rawInput": { "plan": "# From input" } });
    assert!(says(&draw(request(only_input, plan_options()), 768.0, false, false), "From input"));
    let only_content = json!({ "toolCallId": "t", "kind": "switch_mode", "title": "Approve Plan", "content": [words("# From content")] });
    assert!(says(&ask(only_content), "From content"));
    // No plan to read: the plain card, with every option.
    let rt = draw(request(json!({ "toolCallId": "t", "kind": "switch_mode", "title": "Approve Plan", "rawInput": {} }), plan_options()), 768.0, false, false);
    assert!(find(&rt, "plan-review-body").is_none());
    for id in PLAN_IDS {
        at(&rt, &format!("permission-option-{id}"));
    }
}

#[test]
fn other_mode_switches_keep_the_plain_card() {
    let enter = json!({ "toolCallId": "t", "kind": "switch_mode", "title": "EnterPlanMode", "rawInput": {} });
    assert!(find(&ask(enter), "plan-review-body").is_none());
    let other = json!({ "toolCallId": "t", "kind": "switch_mode", "title": "Switch to agent", "content": [words("Leave ask mode")] });
    at(&ask(other), "permission-detail");
}

#[test]
fn the_exit_plan_card_fits_a_narrow_pane_and_names_who_asks() {
    for (width, phone) in [(300.0, false), (304.0, true)] {
        let rt = draw(request(exit_plan("# Plan\n\n- one\n- two"), plan_options()), width, phone, true);
        at(&rt, "permission-asking");
        assert!(mentions(&rt, "Claude"));
        let whole = at(&rt, "permission-p").rect;
        for id in PLAN_IDS {
            let [x, y, w, h] = at(&rt, &format!("permission-option-{id}")).rect;
            assert!(x >= -0.5 && x + w <= width + 0.5 && y + h <= whole[1] + whole[3] + 0.5, "{id} at {x},{y} {w}x{h}");
        }
    }
}

#[test]
fn the_exit_plan_row_names_the_plan_and_opens_it_as_markdown() {
    let mut call = exit_plan("# Ship the fold\n\n- one");
    call["_meta"] = json!({ "claudeCode": { "toolName": "ExitPlanMode" } });
    let said = |call: &Value| {
        let s = describe(&obj(call.clone()));
        format!("{} {}", s.verb, s.primary).trim().to_owned()
    };
    assert_eq!(said(&call), "Proposing plan Ship the fold");
    call["status"] = json!("completed");
    call["title"] = json!("Exited Plan Mode");
    call["rawOutput"] = json!("User has approved your plan.");
    assert_eq!(said(&call), "Approved plan Ship the fold");
    let rt = draw(Drawn::Tool(obj(call.clone())), 600.0, false, false);
    at(&rt, "tool-plan");
    assert!(says(&rt, "Ship the fold") && !mentions(&rt, "# Ship"));

    call["status"] = json!("failed");
    call["title"] = json!("Approve Plan");
    call["content"] = json!([words("```\nThe user doesn't want to proceed.\n```")]);
    assert_eq!(said(&call), "Kept planning Ship the fold");
    let rt = draw(Drawn::Tool(obj(call)), 600.0, false, false);
    at(&rt, "tool-plan");
    assert!(says(&rt, "The user doesn't want to proceed."));

    let restored = json!({ "toolCallId": "t", "kind": "switch_mode", "status": "completed", "title": "Exited Plan Mode" });
    assert_eq!(said(&restored), "Approved plan");
    let enter = json!({ "toolCallId": "t", "kind": "switch_mode", "status": "completed", "title": "EnterPlanMode" });
    assert_eq!(said(&enter), "Switched mode EnterPlanMode");
}

// F30

fn hunk(old: &str, new: &str) -> Value {
    json!({ "type": "diff", "path": "/w/a.rs", "oldText": old, "newText": new })
}

fn edit(content: Value, locations: Value) -> Drawn {
    Drawn::Tool(obj(json!({ "toolCallId": "t", "kind": "edit", "status": "completed", "content": content, "locations": locations })))
}

#[test]
fn each_hunk_counts_and_opens_from_its_own_line() {
    let mut rt = draw(
        edit(
            json!([hunk("a\nb\nc", "a\nB\nc\nd"), hunk("x\ny", "X\ny")]),
            json!([{ "path": "/w/a.rs", "line": 40 }, { "path": "/w/a.rs", "line": 120 }]),
        ),
        600.0,
        false,
        false,
    );
    let shown = texts(&rt);
    for n in ["40", "41", "43", "120", "121"] {
        assert!(shown.iter().any(|t| t == n), "gutter {n} in {shown:?}");
    }
    assert_eq!(at(&rt, "tool-diff-0-head").label.as_deref(), Some("Open a.rs at line 41"));
    tap(&mut rt, "tool-diff-0-head");
    tap(&mut rt, "tool-diff-1-head");
    assert_eq!(rt.state.seen, ["/w/a.rs:Some(41)", "/w/a.rs:Some(120)"]);
}

#[test]
fn a_diff_without_a_matching_line_counts_from_one() {
    for locations in [json!([{ "path": "/w/a.rs" }]), json!([{ "path": "/w/b.rs", "line": 40 }]), json!([{ "path": "/w/a.rs", "line": 0 }]), json!([])] {
        let mut rt = draw(edit(json!([hunk("a", "b")]), locations), 600.0, false, false);
        tap(&mut rt, "tool-diff-0-head");
        assert_eq!(rt.state.seen, ["/w/a.rs:Some(1)"]);
    }
}
