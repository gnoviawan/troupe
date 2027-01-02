//! The shapes the host's Codex adapter (`acp::vendor::codex`) hands the chat.

use serde_json::{Value, json};

use crate::chat::approvals::{explanation, permission_tool_title};
use crate::chat::elicitation::{Field, Form};
use crate::chat::elicitation_questions::{answers, question_shape};
use crate::chat::tool_call::{describe, icon_name};
use crate::chat::tool_names::external_mcp_server;
use crate::chat::tool_results::{ask_user_answer, ask_user_answer_line, subagent_start_run_id};

fn obj(v: Value) -> model::acp::types::Object {
    serde_json::from_value(v).unwrap()
}

fn content(text: &str) -> Value {
    json!([{ "type": "content", "content": { "type": "text", "text": text } }])
}

fn call(server: &str, tool: &str, arguments: Value, result: &str) -> model::acp::types::Object {
    obj(json!({
        "toolCallId": "call_1", "title": format!("{server}: {tool}"), "status": "completed",
        "rawInput": { "server": server, "tool": tool, "arguments": arguments },
        "rawOutput": { "result": { "content": [{ "type": "text", "text": result }], "structuredContent": null }, "error": null },
        "content": content(result),
        "_meta": { "is_mcp_tool_call": true },
    }))
}

#[test]
fn codex_mcp_calls_read_as_tools() {
    for kind in [None, Some("other")] {
        let mut ask = call("troupe", "ask_user", json!({ "question": "Which branch?" }), r#"{"answers":["main"],"free_text":null,"cancelled":false}"#);
        if let Some(kind) = kind {
            ask.insert("kind".into(), json!(kind));
        }
        let row = describe(&ask);
        assert_eq!((row.verb.as_str(), row.primary.as_str()), ("Asked", "Which branch?"));
        assert_eq!(icon_name(&ask), "question");
        assert_eq!(ask_user_answer_line(ask_user_answer(&ask).as_ref()).as_deref(), Some("main"));
    }
    let start = call("troupe", "subagent_start", json!({ "agent": "codex", "title": "Review" }), r#"{"subagentId":"run-1"}"#);
    assert_eq!(describe(&start).primary, "Review");
    assert_eq!(subagent_start_run_id(&start).as_deref(), Some("run-1"));
    let other = call("github", "create_issue", json!({}), "ok");
    assert_eq!(external_mcp_server(&other).as_deref(), Some("github"));
    assert_eq!(external_mcp_server(&call("troupe-config", "ask_user", json!({}), "{}")).as_deref(), Some("troupe-config"));
}

#[test]
fn other_inputs_are_not_unwrapped() {
    let input = json!({ "question": "q", "arguments": { "question": "x" } });
    assert_eq!(super::arguments(&input), &input);
}

#[test]
fn codex_approvals_show_their_text() {
    let asked = obj(json!({ "toolCallId": "call_1", "kind": "other", "title": "docs: write",
        "content": content("{\n  \"query\": \"acp\"\n}") }));
    let title = permission_tool_title(Some(&asked));
    assert_eq!(title, "docs: write");
    assert_eq!(explanation(Some(&asked), &[&title]).as_deref(), Some("{\n  \"query\": \"acp\"\n}"));
    let edit = obj(json!({ "toolCallId": "e", "kind": "edit", "title": "Edit files", "content": content("/w/a\n/w/b") }));
    assert_eq!(explanation(Some(&edit), &["Edit files"]).as_deref(), Some("/w/a\n/w/b"));
}

#[test]
fn codex_questions_fit_the_stepper() {
    let field = |name: &str, kind: &str, required: bool, options: &[&str]| Field {
        name: name.into(),
        kind: kind.into(),
        required,
        title: Some("Env".into()),
        description: Some("Which environment?".into()),
        options: options.iter().map(|o| ((*o).to_owned(), (*o).to_owned(), None)).collect(),
    };
    let fields = [field("env", "enum", true, &["Prod"]), field("why", "enum", true, &["Dev"]), field("env_custom", "string", false, &[]), field("why_custom", "string", false, &[])];
    let shape = question_shape(&fields).expect("a question batch");
    let mut form = Form::default();
    form.text("env").text = "mine".into();
    form.text("why").text = "because".into();
    assert_eq!(Value::Object(answers(&shape, &form, None)), json!({ "env_custom": "mine", "why_custom": "because" }));
}

#[test]
fn a_question_still_waiting_is_no_answer() {
    let waiting = r#"{"status":"still_waiting","question":"Which branch?","message":"The user has not answered yet."}"#;
    let ask = call("troupe", "ask_user", json!({ "question": "Which branch?" }), waiting);
    assert_eq!(ask_user_answer(&ask), None);
}
