use model::acp::opencode::TOOL_META;
use serde_json::json;

use super::*;
use crate::chat::elicitation::{Field, Form};
use crate::chat::elicitation_questions::question_shape;
use crate::chat::opencode_asks as asks;
use crate::chat::tool_call::{describe as row, icon_name};

fn obj(mut v: Value, meta: Value) -> Object {
    v["_meta"] = json!({ TOOL_META: meta });
    serde_json::from_value(v).expect("a tool call")
}

#[test]
fn a_row_reads_the_hosts_label() {
    let meta = json!({ "name": "skill", "label": { "now": "Using skill", "done": "Used skill", "subject": "OpenCode", "icon": "skill" } });
    let running = obj(json!({ "title": "Used skill OpenCode", "status": "in_progress" }), meta.clone());
    assert_eq!((row(&running).verb.as_str(), row(&running).primary.as_str()), ("Using skill", "OpenCode"));
    assert_eq!(icon_name(&running), "skill");
    let done = obj(json!({ "title": "Used skill OpenCode", "status": "completed" }), meta);
    assert_eq!(row(&done).verb, "Used skill");
    let bare = obj(json!({ "status": "completed" }), json!({ "name": "execute", "label": { "now": "Looking up tools", "done": "Looked up tools", "subject": "", "icon": "?" } }));
    assert_eq!((row(&bare).verb.as_str(), row(&bare).primary.as_str(), icon_name(&bare)), ("", "Looked up tools", "tool"));
}

#[test]
fn a_troupe_tool_in_a_script_keeps_its_usual_row() {
    let call = obj(
        json!({ "title": "mcp__troupe__ask_user", "status": "completed", "rawInput": { "question": "Which?", "code": "x" },
            "content": [{ "type": "content", "content": { "type": "text", "text": "null" } }],
            "rawOutput": { "metadata": {}, "result": { "answers": ["A"], "free_text": null, "cancelled": false } } }),
        json!({ "name": "execute", "script": "x" }),
    );
    assert_eq!((row(&call).verb.as_str(), row(&call).primary.as_str()), ("Asked", "Which?"));
    assert!(!has_script(&call));
    let answer = crate::chat::tool_results::ask_user_answer(&call);
    assert_eq!(crate::chat::tool_results::ask_user_answer_line(answer.as_ref()).as_deref(), Some("A"));
}

#[test]
fn exits_counts_and_calls_show() {
    let failed = obj(json!({ "kind": "execute", "title": "make", "status": "failed" }), json!({ "name": "shell", "exit": 2 }));
    assert_eq!(row(&failed).detail.as_deref(), Some("exit 2"));
    let big = obj(json!({ "kind": "edit", "content": [{ "type": "diff", "path": "/a", "newText": "x\n" }] }), json!({ "name": "write", "stat": { "added": 9000, "removed": 0 } }));
    assert_eq!(row(&big).diff_stat, Some((9000, 0)));
    let script = obj(json!({}), json!({ "name": "execute", "script": "x", "label": {}, "calls": [{ "tool": "a.b", "status": "completed" }, { "tool": "fetch", "status": "error" }] }));
    assert!(has_script(&script));
    assert_eq!(calls(&script), ["a.b", "fetch \u{b7} failed"]);
}

fn edit() -> Object {
    obj(
        json!({ "title": "a.txt", "kind": "edit", "rawInput": { "path": "a.txt", "oldString": "a" }, "content": [{ "type": "diff", "path": "/w/a.txt", "oldText": "a", "newText": "b" }] }),
        json!({ "name": "edit", "verb": "edit", "subject": "a.txt", "stops": true, "always": "Always allow editing all files" }),
    )
}

#[test]
fn an_approval_names_the_action_and_what_each_answer_does() {
    let call = edit();
    let a = ask(Some(&call)).expect("an ask");
    assert_eq!(a.lead(None), "The agent is waiting for permission to edit");
    assert_eq!(a.lead(Some("OpenCode")), "OpenCode sub-agent wants to edit");
    let of_a_teammate = a.clone().of(Some("Raka"));
    assert_eq!(of_a_teammate.lead(None), "Raka wants to edit");
    assert_eq!(of_a_teammate.lead(Some("OpenCode")), "OpenCode sub-agent wants to edit");
    assert_eq!(a.label("reject_once").as_deref(), Some("Reject and stop"));
    assert_eq!(a.label("allow_always").as_deref(), Some("Always allow editing all files"));
    assert_eq!(a.label("allow_once"), None);
    assert!(a.note().contains("saves a rule for this project") && a.note().ends_with("Reject stops the agent."));
    assert_eq!(a.input(Some(&call)), None, "the preview shows the change");
}

#[test]
fn an_approval_shows_the_input_the_subject_leaves_out() {
    let input = |call: Value, name: &str, subject: &str| {
        let call = obj(call, json!({ "name": name, "verb": "run", "subject": subject, "stops": false }));
        let a = ask(Some(&call)).expect("an ask");
        assert_eq!(a.label("reject_once"), None);
        a.input(Some(&call))
    };
    assert_eq!(input(json!({ "rawInput": { "code": "await f()\n" } }), "execute", "x").as_deref(), Some("await f()"));
    assert_eq!(input(json!({ "rawInput": { "path": "a" } }), "read", "a"), None);
    assert_eq!(input(json!({ "rawInput": { "command": "ls", "cwd": "/w" } }), "shell", "ls"), None);
    assert_eq!(input(json!({ "rawInput": { "command": "ls", "workdir": "sub" } }), "shell", "ls").as_deref(), Some("In folder sub"));
    assert!(input(json!({ "rawInput": { "repo": "r" } }), "gh_x", "X").is_some_and(|i| i.contains("\"repo\": \"r\"")));
    assert_eq!(ask(Some(&obj(json!({}), json!({ "name": "read" })))), None);
}

#[test]
fn an_approval_sentence_ends_right_after_the_subject() {
    let of = |subject: &str| ask(Some(&obj(json!({}), json!({ "name": "edit", "verb": "edit", "subject": subject })))).expect("an ask");
    let a = of("src/retry.rs");
    let (words, range) = a.words(None, false, false);
    assert_eq!(words, "The agent is waiting for permission to edit src/retry.rs.");
    assert_eq!(&words[range], "src/retry.rs");
    assert_eq!(a.words(Some("Ada"), true, false).0, "Ada sub-agent wants to edit src/retry.rs in its worktree.");
    let long = "a".repeat(80);
    assert!(of(&long).words(None, false, true).0.ends_with(&format!(" {}….", "a".repeat(60))));
    assert!(of(&long).words(None, false, false).0.ends_with(&format!(" {long}.")));
}

fn question(name: &str, required: bool) -> Field {
    Field { name: name.into(), kind: "enum".into(), required, title: Some("T".into()), description: None, options: vec![("a".into(), "A".into(), None)] }
}

#[test]
fn only_opencode_questions_stop_and_required_ones_cannot_be_skipped() {
    assert!(asks::stops(&[question("troupe_oc_q000", false)]));
    assert!(!asks::stops(&[question("troupe_oc_s000", true)]) && asks::shaped(&[question("troupe_oc_s000", true)]));
    assert!(!asks::shaped(&[question("q0", false)]) && !asks::shaped(&[question("troupe_oc_quick", false)]));
    let shape = question_shape(&[question("troupe_oc_s000", true)]).expect("a shape");
    assert_eq!(Form::default().question_skip(&shape), None);
    let other = question_shape(&[question("q0", true)]).expect("a shape");
    assert!(Form::default().question_skip(&other).is_some());
    assert_eq!(asks::note(&shape.questions, Some("Web Search".into())), None);
}
