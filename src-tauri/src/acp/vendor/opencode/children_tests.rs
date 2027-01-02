//! Frames follow what OpenCode 2.7.0 sends.

use std::time::Duration;

use serde_json::{json, Value};

use crate::acp::vendor::opencode::tests::{init_result, options, Rig};
use crate::acp::vendor::opencode::{Chat, Launch, Role};
use crate::acp::vendor::{call, note, Out, Side};

const META: &str = "opencode/child-session";
const FACTS: &str = "troupe/opencodeChild";

fn chat<'a>(rig: &'a Rig) -> &'a Chat {
    match &rig.adapter.side {
        Side::OpenCode(side) => &side.ctx.chats["ses_1"],
        _ => unreachable!(),
    }
}

fn root_of(rig: &Rig, child: &str) -> Option<String> {
    match &rig.adapter.side {
        Side::OpenCode(side) => side.ctx.live.root(child),
        _ => unreachable!(),
    }
}

fn rig_with(role: Role, init: Value) -> Rig {
    let mut rig = Rig::bare(Launch {
        role,
        ..Launch::default()
    });
    rig.host(
        0,
        "initialize",
        json!({ "protocolVersion": 1, "clientCapabilities": {} }),
    );
    rig.reply(0, init);
    let cwd = rig.cwd();
    rig.host(1, "session/new", json!({ "cwd": cwd, "mcpServers": [] }));
    let mut opened = options("build");
    opened["sessionId"] = json!("ses_1");
    rig.reply(1, opened);
    rig.prompt(2, "go");
    rig
}

fn rig() -> Rig {
    rig_with(Role::Chat, init_result("2.7.0"))
}

fn old() -> Rig {
    let mut init = init_result("2.1.0");
    init["agentCapabilities"]["_meta"] = json!({});
    rig_with(Role::Chat, init)
}

fn kid(child: &str, parent: &str, mut body: Value) -> Value {
    body["rootSessionId"] = json!("ses_1");
    body["childSessionId"] = json!(child);
    body["parentSessionId"] = json!(parent);
    body["depth"] = json!(if parent == "ses_1" { 1 } else { 2 });
    body["title"] = json!("Look around");
    note("opencode/session/child_update", body)
}

fn status(rig: &mut Rig, child: &str, status: &str) -> Out {
    rig.agent(kid(
        child,
        "ses_1",
        json!({ "type": "status", "status": status }),
    ))
}

fn inner(rig: &mut Rig, child: &str, mut update: Value) -> Out {
    update["_meta"] =
        json!({ META: { "id": child, "parentID": "ses_1", "depth": 1, "title": "Look around" } });
    rig.agent(kid(
        child,
        "ses_1",
        json!({ "type": "update", "update": update }),
    ))
}

fn input() -> Value {
    json!({ "agent": "explore", "description": "Look around", "prompt": "Find the bug", "model": "mock/m1" })
}

fn start(call: &str, input: Value) -> [Value; 2] {
    [
        json!({ "sessionUpdate": "tool_call", "toolCallId": call, "name": "subagent", "title": "subagent",
            "kind": "think", "status": "pending", "locations": [], "rawInput": {} }),
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": call, "status": "in_progress",
            "kind": "think", "title": "subagent", "locations": [], "rawInput": input }),
    ]
}

fn launched(call: &str, child: &str) -> Value {
    json!({ "sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed", "locations": [],
        "content": [{ "type": "content", "content": { "type": "text",
            "text": format!("The subagent is working in the background (sessionID: {child}). DO NOT sleep, poll") } }],
        "rawOutput": { "metadata": { "sessionID": child, "status": "running", "truncated": false } } })
}

fn say(words: &str) -> Value {
    json!({ "sessionUpdate": "agent_message_chunk", "messageId": "msg_1", "content": { "type": "text", "text": words } })
}

fn begin(rig: &mut Rig, call: &str, input: Value) -> Vec<Value> {
    start(call, input)
        .into_iter()
        .flat_map(|u| rig.update(u).host)
        .collect()
}

/// Launch `child` as OpenCode 2.7 does. Returns what the host saw.
fn launch(rig: &mut Rig, call: &str, child: &str) -> Vec<Value> {
    let mut seen = begin(rig, call, input());
    seen.extend(status(rig, child, "created").host);
    seen.extend(rig.update(launched(call, child)).host);
    seen.extend(status(rig, child, "running").host);
    seen
}

fn updates(frames: &[Value]) -> Vec<(String, Value)> {
    frames
        .iter()
        .filter(|f| f["method"] == "session/update")
        .map(|f| {
            (
                f["params"]["sessionId"].as_str().unwrap().to_string(),
                f["params"]["update"].clone(),
            )
        })
        .collect()
}

fn states(frames: &[Value]) -> Vec<Value> {
    updates(frames)
        .into_iter()
        .filter(|(_, u)| u["sessionUpdate"] == "subagent_update")
        .map(|(_, u)| u["state"].clone())
        .collect()
}

fn ask(id: u64, child: &str) -> Value {
    call(
        json!(id),
        "session/request_permission",
        json!({ "sessionId": "ses_1",
        "toolCall": { "toolCallId": format!("{child}:c1"), "title": "echo hi", "kind": "execute", "status": "pending",
            "_meta": { META: { "id": child, "parentID": "ses_1", "depth": 1, "title": "Look around" } } },
        "options": [{ "optionId": "once", "kind": "allow_once", "name": "Allow once" }] }),
    )
}

#[test]
fn the_adapter_asks_for_child_updates() {
    let mut rig = Rig::bare(Launch::default());
    let out = rig.host(
        0,
        "initialize",
        json!({ "protocolVersion": 1,
        "clientCapabilities": { "_meta": { "terminal_output_delta": true } } }),
    );
    let meta = &out.agent[0]["params"]["clientCapabilities"]["_meta"];
    assert_eq!(meta["opencode/child-session-updates"], json!(true));
    assert_eq!(meta["terminal_output_delta"], json!(true));
}

#[test]
fn a_child_gets_one_card_with_its_role_and_prompt() {
    let mut rig = rig();
    let seen = updates(&launch(&mut rig, "c1", "ses_k"));
    assert_eq!(seen.len(), 1, "{seen:?}");
    let (on, card) = &seen[0];
    assert_eq!(on, "ses_1");
    assert_eq!(card["sessionUpdate"], "subagent_update");
    assert_eq!(card["sessionId"], "ses_k");
    assert_eq!(card["title"], "Look around");
    assert_eq!(card["state"], json!({ "state": "running" }));
    assert_eq!(
        card["_meta"][FACTS],
        json!({ "role": "explore", "prompt": "Find the bug", "model": "mock/m1" })
    );
    assert_eq!(chat(&rig).children, 1);
    assert_eq!(root_of(&rig, "ses_k").as_deref(), Some("ses_1"));

    rig.reply(2, json!({ "stopReason": "end_turn" }));
    assert_eq!(chat(&rig).children, 1, "the child outlives the turn");
    let seen = updates(&inner(&mut rig, "ses_k", say("Found it")).host);
    assert_eq!(seen[0].0, "ses_k");
    assert_eq!(seen[0].1["content"]["text"], "Found it");

    let seen = updates(&status(&mut rig, "ses_k", "completed").host);
    assert_eq!(seen[0].1["sessionUpdate"], "session_message");
    assert_eq!(seen[0].1["content"][0]["text"], "Found it");
    assert_eq!(
        seen[1].1["state"],
        json!({ "state": "idle", "stopReason": "end_turn" })
    );
    assert_eq!(chat(&rig).children, 0);
}

#[test]
fn child_tools_lose_the_prefix_and_child_status_stays_out() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_k");
    let seen = updates(
        &inner(
            &mut rig,
            "ses_k",
            json!({ "sessionUpdate": "tool_call", "toolCallId": "ses_k:t",
        "name": "read", "title": "Look around: read", "kind": "read", "status": "pending" }),
        )
        .host,
    );
    assert_eq!(seen[0].1["title"], "read");
    assert_eq!(seen[0].1["toolCallId"], "ses_k:t");
    let retry = json!({ "sessionUpdate": "session_info_update", "_meta": { "opencode/retry": { "attempt": 2 } } });
    assert!(inner(&mut rig, "ses_k", retry).host.is_empty());
}

#[test]
fn failures_and_interrupts_end_the_card() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_a");
    launch(&mut rig, "c2", "ses_b");
    assert_eq!(chat(&rig).children, 2);
    let out = rig.agent(kid(
        "ses_a",
        "ses_1",
        json!({ "type": "status", "status": "failed",
        "error": { "type": "provider.auth", "message": "Bad key" } }),
    ));
    assert_eq!(
        states(&out.host),
        [json!({ "state": "idle", "stopReason": "error", "error": { "message": "Bad key" } })]
    );
    let out = status(&mut rig, "ses_b", "interrupted");
    assert_eq!(
        states(&out.host),
        [json!({ "state": "idle", "stopReason": "cancelled" })]
    );
    assert_eq!(chat(&rig).children, 0);
}

#[test]
fn a_child_without_a_call_gets_a_card() {
    let mut rig = rig();
    let seen = updates(&status(&mut rig, "ses_k", "created").host);
    assert_eq!(seen[0].1["title"], "Look around");
    assert_eq!(chat(&rig).children, 1);
}

#[test]
fn parallel_launches_keep_their_own_facts() {
    let mut rig = rig();
    begin(
        &mut rig,
        "c1",
        json!({ "agent": "a", "description": "One", "prompt": "p1" }),
    );
    begin(
        &mut rig,
        "c2",
        json!({ "agent": "b", "description": "Two", "prompt": "p2" }),
    );
    status(&mut rig, "ses_k", "created");
    let seen = updates(&rig.update(launched("c2", "ses_k")).host);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1["title"], "Two");
    assert_eq!(seen[0].1["_meta"][FACTS]["role"], "b");
}

#[test]
fn a_failed_launch_shows_as_it_came() {
    let mut rig = rig();
    assert!(begin(&mut rig, "c1", input()).is_empty());
    let seen = updates(&rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1",
        "status": "failed", "kind": "think", "rawInput": input(), "rawOutput": { "error": "Unknown agent: x" } })).host);
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[2].1["status"], "failed");
}

#[test]
fn a_launch_no_child_answers_stays_the_card() {
    let mut rig = rig();
    let mut again = input();
    again["sessionID"] = json!("ses_old");
    begin(&mut rig, "c1", again);
    let seen = updates(&rig.update(launched("c1", "ses_old")).host);
    assert_eq!(seen.len(), 3);
    let words = seen[2].1["content"][0]["content"]["text"].as_str().unwrap();
    assert!(!words.contains("DO NOT"), "{words}");
    assert_eq!(seen[2].1["rawOutput"]["metadata"]["status"], "running");
    assert_eq!(root_of(&rig, "ses_old").as_deref(), Some("ses_1"));
    assert_eq!(chat(&rig).children, 0);
}

#[test]
fn a_held_launch_is_shown_when_the_prompt_ends() {
    let mut rig = rig();
    begin(&mut rig, "c1", input());
    let out = rig.reply(2, json!({ "stopReason": "cancelled" }));
    assert_eq!(updates(&out.host).len(), 2);
    assert_eq!(out.host.last().unwrap()["id"], 2);
}

#[test]
fn replay_teaches_children_and_holds_nothing() {
    let mut rig = rig();
    rig.reply(2, json!({ "stopReason": "end_turn" }));
    let cwd = rig.cwd();
    rig.host(
        3,
        "session/load",
        json!({ "sessionId": "ses_1", "cwd": cwd, "mcpServers": [] }),
    );
    assert_eq!(begin(&mut rig, "c1", input()).len(), 2);
    assert_eq!(rig.update(launched("c1", "ses_k")).host.len(), 1);
    assert_eq!(root_of(&rig, "ses_k").as_deref(), Some("ses_1"));
}

#[test]
fn a_follow_up_to_an_idle_child_gets_a_new_card() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_k");
    status(&mut rig, "ses_k", "completed");
    let again = json!({ "agent": "explore", "description": "Again", "prompt": "More", "sessionID": "ses_k" });
    begin(&mut rig, "c2", again.clone());
    let seen = updates(&rig.update(launched("c2", "ses_k")).host);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1["sessionId"], "ses_k.2");
    assert_eq!(seen[0].1["_meta"][FACTS]["prompt"], "More");
    assert!(status(&mut rig, "ses_k", "running").host.is_empty());
    // A follow-up to a running child joins its run.
    begin(&mut rig, "c3", again);
    assert!(rig.update(launched("c3", "ses_k")).host.is_empty());
    assert_eq!(
        updates(&inner(&mut rig, "ses_k", say("more")).host)[0].0,
        "ses_k.2"
    );
    assert_eq!(chat(&rig).children, 1);
}

#[test]
fn a_child_runs_on_while_its_own_child_runs() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_k");
    for u in start("ses_k:c9", input()) {
        assert!(inner(&mut rig, "ses_k", u).host.is_empty());
    }
    let nested = |s: &str| kid("ses_n", "ses_k", json!({ "type": "status", "status": s }));
    let seen = updates(&rig.agent(nested("created")).host);
    assert_eq!(seen[0].0, "ses_k");
    assert!(inner(&mut rig, "ses_k", launched("ses_k:c9", "ses_n"))
        .host
        .is_empty());
    assert_eq!(root_of(&rig, "ses_n").as_deref(), Some("ses_1"));
    assert!(status(&mut rig, "ses_k", "completed").host.is_empty());
    assert_eq!(chat(&rig).children, 2);
    rig.agent(nested("completed"));
    assert!(status(&mut rig, "ses_k", "running").host.is_empty());
    assert_eq!(
        states(&status(&mut rig, "ses_k", "completed").host).len(),
        1
    );
    assert_eq!(chat(&rig).children, 0);
}

#[test]
fn a_waiting_child_that_never_wakes_ends() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_k");
    let nested = |s: &str| kid("ses_n", "ses_k", json!({ "type": "status", "status": s }));
    rig.agent(nested("created"));
    status(&mut rig, "ses_k", "completed");
    rig.agent(nested("completed"));
    let out = rig.tick(Duration::from_secs(6));
    assert_eq!(
        states(&out.host),
        [json!({ "state": "idle", "stopReason": "end_turn" })]
    );
}

#[test]
fn stopping_one_child_interrupts_it() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_k");
    let out = rig.notify("session/cancel", json!({ "sessionId": "ses_k" }));
    assert_eq!(out.agent.len(), 1);
    assert_eq!(out.agent[0]["method"], "session/close");
    assert_eq!(out.agent[0]["params"]["sessionId"], "ses_k");
    let out = rig.tick(Duration::from_secs(5));
    assert_eq!(
        states(&out.host),
        [json!({ "state": "idle", "stopReason": "cancelled" })]
    );
}

#[test]
fn a_child_request_goes_to_the_child() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_k");
    let out = rig.agent(ask(7, "ses_k"));
    assert_eq!(states(&out.host), [json!({ "state": "requires_action" })]);
    let asked = out.host.last().unwrap();
    assert_eq!(asked["params"]["sessionId"], "ses_k");
    let out = rig.adapter.host_sent(
        json!({ "jsonrpc": "2.0", "id": 7, "result": { "outcome": { "outcome": "cancelled" } } }),
    );
    assert_eq!(states(&out.host), [json!({ "state": "running" })]);
    assert_eq!(out.agent.len(), 1);
}

#[test]
fn a_child_form_goes_to_the_child() {
    let mut rig = rig();
    launch(&mut rig, "c1", "ses_k");
    let form = |id: u64, extra: Value| {
        let mut params = json!({ "mode": "form", "sessionId": "ses_1", "requestedSchema": { "type": "object", "properties": {} } });
        params
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        call(json!(id), "elicitation/create", params)
    };
    let out = rig.agent(form(8, json!({ "message": "Look around: Web Search" })));
    assert_eq!(out.host.last().unwrap()["params"]["sessionId"], "ses_k");
    let out = rig.agent(form(
        9,
        json!({ "message": "Questions", "toolCallId": "c5" }),
    ));
    assert_eq!(out.host[0]["params"]["sessionId"], "ses_1");
}

#[test]
fn a_request_of_an_unknown_child_stays_on_the_chat() {
    let mut rig = rig();
    let out = rig.agent(ask(7, "ses_x"));
    assert_eq!(out.host[0]["params"]["sessionId"], "ses_1");
    assert_eq!(root_of(&rig, "ses_x").as_deref(), Some("ses_1"));
}

#[test]
fn without_child_updates_projected_traffic_joins_the_launch_call() {
    let mut rig = old();
    assert_eq!(begin(&mut rig, "c1", input()).len(), 2);
    let mark =
        json!({ META: { "id": "ses_k", "parentID": "ses_1", "depth": 1, "title": "Look around" } });
    let mut chunk = say("child text");
    chunk["_meta"] = mark.clone();
    let seen = updates(&rig.update(chunk.clone()).host);
    assert_eq!(seen[0].1["_meta"]["claudeCode"]["parentToolUseId"], "c1");
    let retry = json!({ "sessionUpdate": "session_info_update", "_meta": { META: mark[META], "opencode/retry": { "attempt": 1 } } });
    assert!(rig.update(retry).host.is_empty());
    rig.update(launched("c1", "ses_k"));
    let seen = updates(&rig.update(chunk.clone()).host);
    assert_eq!(seen[0].1["_meta"]["claudeCode"]["parentToolUseId"], "c1");
    chunk["_meta"][META]["id"] = json!("ses_other");
    assert!(rig.update(chunk).host.is_empty(), "no card to hold it");
    assert_eq!(root_of(&rig, "ses_other").as_deref(), Some("ses_1"));
}

#[test]
fn a_headless_run_counts_children_and_shows_none() {
    let mut rig = rig_with(Role::Headless, init_result("2.7.0"));
    assert!(launch(&mut rig, "c1", "ses_k").is_empty());
    assert!(inner(&mut rig, "ses_k", say("child text")).host.is_empty());
    assert_eq!(chat(&rig).children, 1);
    assert_eq!(
        rig.agent(ask(7, "ses_k")).host[0]["params"]["sessionId"],
        "ses_1"
    );
}
