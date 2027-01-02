use super::super::tests::Rig;
use super::super::{text_content, Launch};
use super::*;

fn last(out: Out) -> Value {
    out.host.last().expect("a frame")["params"]["update"].clone()
}

fn start(rig: &mut Rig, id: &str, name: &str, kind: &str, input: Value) -> Value {
    rig.update(json!({ "sessionUpdate": "tool_call", "toolCallId": id, "name": name, "title": name,
        "kind": kind, "status": "pending", "locations": [], "rawInput": {} }));
    last(rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "title": name,
        "kind": kind, "status": "in_progress", "locations": [], "rawInput": input })))
}

fn end(rig: &mut Rig, id: &str, said: &str, metadata: Value) -> Value {
    last(rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
        "locations": [], "content": [text_content(said)], "rawOutput": { "metadata": metadata } })))
}

fn run(rig: &mut Rig, source: &str, said: &str, metadata: Value) -> (Value, Value) {
    let running = start(rig, "x", "execute", "other", json!({ "code": source }));
    (running, end(rig, "x", said, metadata))
}

fn meta(update: &Value) -> &Value {
    &update["_meta"][TOOL_META]
}

fn with(role: Role) -> Rig {
    Rig::with(Launch { role, ..Launch::default() })
}

#[test]
fn every_update_names_its_tool() {
    let mut rig = Rig::new();
    let running = start(&mut rig, "r", "read", "read", json!({ "path": "a.txt" }));
    assert_eq!(meta(&running), &json!({ "name": "read" }));
    assert_eq!(running["title"], "read");
    assert_eq!(meta(&end(&mut rig, "r", "hi", json!({})))["name"], "read");
}

#[test]
fn a_script_that_calls_one_troupe_tool_reads_as_that_tool() {
    let mut rig = Rig::new();
    let source = r#"search({query:"ask"}); return await tools.troupe.ask_user({question:"Q?"})"#;
    let answer = json!({ "answers": ["A"], "free_text": null, "cancelled": false });
    let (running, done) = run(&mut rig, source, &format!("{answer}\n\nLogs:\nhi"), json!({ "toolCalls": [
        { "tool": "search", "status": "completed", "input": { "query": "ask" } },
        { "tool": "troupe.ask_user", "status": "completed", "input": { "question": "Q?", "options": [] } } ] }));
    assert_eq!(running["title"], "mcp__troupe__ask_user");
    assert_eq!(done["title"], "mcp__troupe__ask_user");
    assert_eq!(done["rawInput"]["question"], "Q?");
    assert_eq!(done["rawOutput"]["result"], answer);
    assert_eq!(meta(&done)["name"], "execute");
    assert_eq!(meta(&done)["script"], source);
    assert_eq!(meta(&done)["calls"], json!([{ "tool": "troupe.ask_user", "status": "completed" }]));
}

#[test]
fn a_result_the_script_dropped_comes_from_the_host() {
    use crate::acp::host_mcp::{CHILD_ARG, ENV_SESSION_ID, ENV_TOKEN};
    let agent = format!("oc-tools-{}", uuid::Uuid::new_v4());
    let mut rig = Rig::with(Launch { agent_id: agent.clone(), ..Launch::default() });
    let server = crate::acp::host_mcp::parent::HostPlanServer::start(vec![], None);
    let (_, token, id) = server.register_session(&agent);
    let cwd = rig.cwd();
    rig.host(7, "session/new", json!({ "cwd": cwd, "mcpServers": [{ "name": "troupe", "command": "t", "args": [CHILD_ARG],
        "env": [{ "name": ENV_TOKEN, "value": token }, { "name": ENV_SESSION_ID, "value": id }] }] }));
    shared::seen_by(&agent).unwrap().returned("ses_1", "subagent_start", "", json!({ "subagentId": "run-1" }));
    let (_, done) = run(&mut rig, "await tools.troupe.subagent_start({})", "null", json!({ "toolCalls": [
        { "tool": "troupe.subagent_start", "status": "completed", "input": { "agent": "codex", "task": "long" } } ] }));
    assert_eq!(done["rawOutput"]["result"]["subagentId"], "run-1");
    assert_eq!(done["rawInput"]["agent"], "codex");
    assert!(done["rawInput"].get("task").is_none());
}

#[test]
fn plan_calls_hide_and_other_scripts_list_their_tools() {
    let mut rig = Rig::new();
    let plan = json!({ "tool": "troupe.plan", "status": "completed", "input": { "todos": [] } });
    let (_, done) = run(&mut rig, "x", "ok", json!({ "toolCalls": [plan, plan] }));
    assert_eq!(done["title"], "mcp__troupe__plan");
    assert!(done["rawInput"].get("todos").is_none(), "the host's own plan event fills the panel");

    let bad = json!({ "tool": "troupe.plan", "status": "error" });
    let (_, done) = run(&mut rig, "x", "no", json!({ "toolCalls": [bad], "error": true }));
    assert_eq!((&done["title"], &done["status"]), (&json!("Update plan"), &json!("failed")));

    let (_, done) = run(&mut rig, "x", "200", json!({ "toolCalls": [
        { "tool": "fetch", "status": "completed", "input": { "method": "GET", "url": "https://a.dev/" } } ] }));
    assert_eq!((&done["kind"], &done["title"]), (&json!("fetch"), &json!("https://a.dev/")));

    let (_, done) = run(&mut rig, "x", "", json!({ "toolCalls": [{ "tool": "github.create_issue", "status": "completed" }] }));
    assert_eq!(done["title"], "mcp__github__create_issue");

    let (_, done) = run(&mut rig, "x", "", json!({ "toolCalls": [{ "tool": "opencode.session.rename", "status": "completed" }] }));
    assert_eq!(done["title"], "Session rename");

    let (running, done) = run(&mut rig, r#"await tools["troupe"].plan({}); await fetch(u)"#, "", json!({ "toolCalls": [
        plan, { "tool": "fetch", "status": "completed" }] }));
    assert_eq!(running["title"], "Ran troupe.plan, fetch");
    assert_eq!(meta(&done)["label"], json!({ "now": "Running", "done": "Ran", "subject": "troupe.plan, fetch", "icon": "execute" }));
}

#[test]
fn failures_read_as_failed_in_chats_only() {
    for (role, want) in [(Role::Chat, "failed"), (Role::Orchestrated, "completed"), (Role::Headless, "completed")] {
        let mut rig = with(role);
        start(&mut rig, "s", "shell", "execute", json!({ "command": "exit 3" }));
        let done = end(&mut rig, "s", "Exit code: 3", json!({ "status": "completed", "exit": 3 }));
        assert_eq!(done["status"], want, "{role:?}");
        let (_, done) = run(&mut rig, "throw 1", "Error", json!({ "toolCalls": [], "error": true }));
        assert_eq!(done["status"], want, "{role:?}");
    }
    let mut rig = Rig::new();
    start(&mut rig, "s", "shell", "execute", json!({ "command": "true" }));
    assert_eq!(end(&mut rig, "s", "", json!({ "status": "completed", "exit": 0 }))["status"], "completed");
    start(&mut rig, "b", "shell", "execute", json!({ "command": "sleep 9" }));
    assert_eq!(end(&mut rig, "b", "", json!({ "status": "running", "shellID": "sh" }))["status"], "completed");
}

#[test]
fn headless_runs_keep_their_calls_as_sent() {
    let mut rig = with(Role::Headless);
    let running = start(&mut rig, "w", "websearch", "other", json!({ "query": "rust" }));
    assert_eq!((&running["kind"], &running["title"]), (&json!("other"), &json!("websearch")));
    assert_eq!(meta(&running)["name"], "websearch");
}

#[test]
fn bare_names_get_labels() {
    let mut rig = Rig::new();
    let running = start(&mut rig, "k", "skill", "other", json!({ "id": "opencode" }));
    assert_eq!(meta(&running)["label"]["now"], "Using skill");
    assert_eq!(end(&mut rig, "k", "", json!({ "name": "OpenCode" }))["title"], "Used skill OpenCode");
    let running = start(&mut rig, "w", "websearch", "other", json!({ "query": "rust" }));
    assert_eq!((&running["kind"], &running["title"]), (&json!("search"), &json!("rust")));
    assert_eq!(start(&mut rig, "g", "grep", "search", json!({ "pattern": "todo" }))["title"], "todo");
    let asked = json!({ "questions": [{ "question": "Which?" }, { "question": "Why?" }] });
    assert_eq!(start(&mut rig, "q", "question", "other", asked)["title"], "Asked Which? and 1 more");
    assert_eq!(start(&mut rig, "t", "troupe_ask_user", "other", json!({}))["title"], "mcp__troupe__ask_user");
    let (running, _) = run(&mut rig, "1+1", "2", json!({ "toolCalls": [] }));
    assert_eq!(running["title"], "Ran script");
}

#[test]
fn an_edit_drops_the_line_its_diff_repeats() {
    let mut rig = Rig::new();
    let diff = json!({ "type": "diff", "path": "/w/a", "oldText": "a\n", "newText": "b\n" });
    let finish = |rig: &mut Rig, said: &str, files: Value| {
        start(rig, "e", "edit", "edit", json!({ "path": "a" }));
        last(rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e", "status": "completed",
            "content": [text_content(said), diff], "rawOutput": { "metadata": { "files": files } } })))
    };
    let one = json!([{ "file": "a", "patch": "" }]);
    assert_eq!(finish(&mut rig, "Edited a (1 replacement)", one.clone())["content"], json!([diff]));
    assert_eq!(list(&finish(&mut rig, "Warning: lint failed", one), "content").len(), 2);
    assert_eq!(list(&finish(&mut rig, "Edited a (2 replacements)", json!([{}, {}])), "content").len(), 2);
}

#[test]
fn large_diffs_and_images_fit_the_client() {
    let mut rig = Rig::new();
    let old: String = (0..6000).map(|i| format!("some line {i}\n")).collect();
    let new = old.replace("some line 4900\n", "new\n");
    start(&mut rig, "e", "edit", "edit", json!({ "path": "a" }));
    let done = last(rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e", "status": "completed",
        "locations": [{ "path": "/w/a" }],
        "content": [{ "type": "diff", "path": "/w/a", "oldText": old, "newText": new }],
        "rawOutput": { "metadata": { "files": [{ "file": "a", "patch": "p".repeat(40_000), "additions": 1 }] } } })));
    assert_eq!(done["locations"], json!([{ "path": "/w/a", "line": 4898 }]));
    assert_eq!(done["rawOutput"]["metadata"]["files"][0], json!({ "file": "a", "additions": 1 }));

    start(&mut rig, "i", "read", "read", json!({ "path": "a.png" }));
    let image = json!({ "type": "content", "content": { "type": "image", "mimeType": "image/png", "data": "A".repeat(200_000) } });
    let done = last(rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "i", "status": "completed", "content": [image] })));
    assert_eq!(done["content"][0]["content"]["_meta"][KEEP_IMAGE], true);
}

#[test]
fn subagent_launches_and_unknown_calls_pass() {
    let mut rig = Rig::only(Tools::default());
    let launch = json!({ "sessionUpdate": "tool_call", "toolCallId": "l", "name": "subagent", "title": "subagent", "kind": "think", "status": "pending" });
    assert_eq!(last(rig.update(launch.clone())), launch);
    let other = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "nobody", "status": "completed" });
    assert_eq!(last(rig.update(other.clone())), other);
}

#[test]
fn a_child_call_keeps_its_prefix_and_marks() {
    let mut rig = Rig::only(Tools::default());
    let mark = json!({ CHILD_META: { "id": "ses_k", "parentID": "ses_1", "depth": 1, "title": "Kid" } });
    let got = last(rig.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "ses_k:1", "name": "skill",
        "title": "Kid: skill", "kind": "other", "status": "pending", "rawInput": { "id": "go" }, "_meta": mark })));
    assert_eq!(got["title"], "Kid: Used skill go");
    assert_eq!(got["_meta"][CHILD_META]["id"], "ses_k");
}
