use agent_client_protocol::v1::schema::CreateElicitationRequest;

use super::super::tests::Rig;
use super::super::{call, Launch, Role, TOOL_META};
use super::*;

fn options() -> Value {
    json!([{ "optionId": "once", "kind": "allow_once", "name": "Allow once" },
        { "optionId": "always", "kind": "allow_always", "name": "Always allow" },
        { "optionId": "reject", "kind": "reject_once", "name": "Reject" }])
}

fn request(rig: &mut Rig, tool: Value) -> Value {
    let out = rig.agent(call(json!(1), "session/request_permission", json!({ "sessionId": "ses_1", "toolCall": tool, "options": options() })));
    out.host[0]["params"].clone()
}

fn meta(rig: &mut Rig, tool: Value) -> Value {
    request(rig, tool)["toolCall"]["_meta"][TOOL_META].clone()
}

#[test]
fn an_edit_says_what_it_does_and_what_always_covers() {
    let mut rig = Rig::new();
    let path = format!("{}/a.txt", rig.cwd());
    let tool = json!({ "toolCallId": "t", "name": "edit", "title": "a.txt", "kind": "edit", "status": "pending",
        "locations": [{ "path": path }], "rawInput": { "path": "a.txt", "oldString": "a", "newString": "b" },
        "content": [{ "type": "diff", "path": path, "oldText": "a\n", "newText": "b\n" }] });
    let got = request(&mut rig, tool.clone());
    assert_eq!(got["options"], options());
    assert_eq!(got["toolCall"]["title"], "a.txt");
    assert_eq!(got["toolCall"]["_meta"][TOOL_META], json!({ "name": "edit", "verb": "edit", "subject": "a.txt",
        "stops": true, "always": "Always allow editing all files" }));
    let mut new = tool;
    new["name"] = json!("write");
    new["content"][0]["oldText"] = Value::Null;
    assert_eq!(meta(&mut rig, new)["verb"], "create");
}

/// A crew member asks each time, so nothing is allowed for the next one.
#[test]
fn an_agent_that_asks_each_time_offers_no_always() {
    let launch = Launch { agent_id: "asks-each-time".into(), ..Launch::default() };
    let mut rig = Rig::with(launch);
    let tool = json!({ "toolCallId": "t", "name": "shell", "title": "ls", "kind": "execute", "rawInput": { "command": "ls" } });
    for strict in [false, true] {
        let _running = super::super::launch::test_asks("asks-each-time", strict);
        let got = request(&mut rig, tool.clone());
        let kinds: Vec<&str> = list(&got, "options").iter().filter_map(|o| text(o, "kind")).collect();
        let all = ["allow_once", "allow_always", "reject_once"];
        let kept: Vec<&str> = all.into_iter().filter(|kind| !strict || *kind != "allow_always").collect();
        assert_eq!(kinds, kept);
        assert_eq!(got["toolCall"]["_meta"][TOOL_META]["always"].is_null(), strict);
    }
}

#[test]
fn each_tool_has_its_verb_and_scope() {
    let mut rig = Rig::new();
    let path = format!("{}/.env", rig.cwd());
    let cases = [
        (json!({ "name": "read", "title": ".env", "kind": "read", "locations": [{ "path": path }], "rawInput": { "path": ".env" } }), "read", ".env", "Always allow reading all files"),
        (json!({ "name": "shell", "title": "git status", "kind": "execute", "rawInput": { "command": "git status" } }), "run", "git status", "Always allow similar commands"),
        (json!({ "name": "websearch", "title": "rust", "kind": "other", "rawInput": { "query": "rust" } }), "search the web for", "rust", "Always allow all web searches"),
        (json!({ "name": "troupe_ask_user", "title": "troupe_ask_user", "kind": "other", "rawInput": {} }), "use", "Ask user", "Always allow this tool"),
        (json!({ "name": "subagent", "title": "subagent", "kind": "think", "rawInput": { "agent": "explore" } }), "start the subagent", "explore", "Always allow explore subagents"),
        (json!({ "name": "read", "title": "/etc/hosts", "kind": "read", "locations": [{ "path": "/etc/hosts" }] }), "read", "/etc/hosts", "Always allow this kind of action"),
    ];
    for (mut tool, verb, subject, always) in cases {
        tool["toolCallId"] = json!("t");
        let got = meta(&mut rig, tool);
        assert_eq!((&got["verb"], &got["subject"], &got["always"]), (&json!(verb), &json!(subject), &json!(always)));
    }
}

#[test]
fn a_refusal_inside_a_script_does_not_stop_the_turn() {
    let mut rig = Rig::new();
    let got = meta(&mut rig, json!({ "toolCallId": "k:t", "name": "execute", "title": "Kid", "kind": "other",
        "rawInput": { "code": "return await fetch('https://a.dev')" },
        "_meta": { CHILD_META: { "id": "k", "parentID": "ses_1", "depth": 1, "title": "Kid" } } }));
    assert_eq!(got["stops"], false);
    assert_eq!(got["subject"], "fetch");
    assert_eq!(got["child"], "Kid");
}

#[test]
fn a_headless_request_only_gains_its_name() {
    let mut rig = Rig::with(Launch { role: Role::Headless, ..Launch::default() });
    assert_eq!(meta(&mut rig, json!({ "toolCallId": "t", "name": "read", "title": "a" })), json!({ "name": "read" }));
}

fn questions(n: usize) -> Value {
    let mut props = serde_json::Map::new();
    for i in 0..n {
        props.insert(format!("q{i}"), json!({ "type": "string", "title": format!("H{i}"), "description": format!("Q{i}?"),
            "oneOf": [{ "const": "A", "title": "A", "description": "a" }] }));
        props.insert(format!("q{i}_custom"), json!({ "type": "string", "title": "other", "description": "Type your own answer" }));
    }
    json!({ "mode": "form", "sessionId": "ses_1", "toolCallId": "t", "message": "Questions",
        "requestedSchema": { "type": "object", "properties": props, "required": [] } })
}

/// The fields as the driver hands them to clients.
fn fields(params: &Value) -> Vec<crate::acp::events::ElicitationField> {
    let request: CreateElicitationRequest = serde_json::from_value(params.clone()).unwrap();
    let agent_client_protocol::v1::schema::ElicitationMode::Form(form) = &request.mode else { panic!("a form") };
    crate::acp::events::elicitation_fields(&form.requested_schema, crate::acp::events::elicitation_allow_other(request.meta.as_ref())).unwrap()
}

fn elicit(rig: &mut Rig, params: Value) -> Value {
    rig.agent(call(json!(9), "elicitation/create", params)).host[0]["params"].clone()
}

fn answer(rig: &mut Rig, content: Value) -> Value {
    rig.adapter.host_sent(reply(json!(9), json!({ "action": "accept", "content": content }))).agent[0]["result"]["content"].clone()
}

#[test]
fn many_questions_keep_their_order() {
    let mut rig = Rig::new();
    let got = fields(&elicit(&mut rig, questions(12)));
    let titles: Vec<String> = got.iter().filter(|f| f.kind == "enum").map(|f| f.title.clone().unwrap()).collect();
    assert_eq!(titles, (0..12).map(|i| format!("H{i}")).collect::<Vec<_>>());
    assert!(got[0].name.starts_with(form::QUESTION));
    let back = answer(&mut rig, json!({ "troupe_oc_q010": "A", "troupe_oc_q002_custom": "mine" }));
    assert_eq!(back, json!({ "q10": "A", "q2_custom": "mine" }));
}

#[test]
fn the_web_search_form_shows_titles() {
    let mut rig = Rig::new();
    let got = fields(&elicit(&mut rig, json!({ "mode": "form", "sessionId": "ses_1", "message": "Web Search",
        "requestedSchema": { "type": "object", "required": ["choice"], "properties": { "choice": { "type": "string",
            "description": "Allow OpenCode to search the web?", "oneOf": [
            { "const": "allow", "title": "Allow search via Exa" }, { "const": "disable", "title": "Disable web search" }] } } } })));
    assert_eq!(got[0].title.as_deref(), Some("Web search"));
    assert!(got[0].required && got[0].name.starts_with(form::SEARCH));
    assert_eq!(got[0].options[0].label, "Allow search via Exa");
    assert_eq!(got[0].options[0].value, "allow");
    assert_eq!(got[0].options[0].description.as_deref(), Some(""));
    assert_eq!(answer(&mut rig, json!({ got[0].name.clone(): "allow" })), json!({ "choice": "allow" }));
}

#[test]
fn a_question_without_options_takes_a_typed_answer() {
    let mut rig = Rig::new();
    let mut params = questions(1);
    params["requestedSchema"]["properties"]["q0"]["oneOf"] = json!([]);
    params["requestedSchema"]["properties"]["q0"]["title"] = json!("");
    let got = fields(&elicit(&mut rig, params));
    assert_eq!(got[0].kind, "multi-enum");
    assert_eq!(got[0].title.as_deref(), Some("Question"));
    assert_eq!(answer(&mut rig, json!({ "troupe_oc_q000_custom": "x" })), json!({ "q0_custom": "x" }));
}

#[test]
fn a_headless_run_leaves_questions_unanswered() {
    let mut rig = Rig::with(Launch { role: Role::Headless, ..Launch::default() });
    let out = rig.agent(call(json!(9), "elicitation/create", questions(1)));
    assert!(out.host.is_empty());
    assert_eq!(out.agent, [reply(json!(9), json!({ "action": "accept", "content": {} }))]);
}
