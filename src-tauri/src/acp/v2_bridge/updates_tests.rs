#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::{json, Value};

use super::bridge_tests::{opened, request, update, CLAUDE};

#[test]
fn what_v1_has_no_words_for_is_dropped() {
    let mut bridge = opened("other");
    for kind in [
        "notice",
        "compaction_update",
        "cursor_update",
        "token_usage",
        "_vendor/new",
        "",
    ] {
        let told = bridge.agent_says(update("s", json!({ "sessionUpdate": kind, "x": 1 })));
        assert!(told.is_empty(), "{kind}");
    }
    for broken in [
        json!({ "method": "session/update" }),
        json!({ "method": "session/update", "params": [] }),
        json!({ "method": "session/update", "params": { "sessionId": "s", "update": "x" } }),
        update("s", json!({ "sessionUpdate": "tool_call_update" })),
        update(
            "s",
            json!({ "sessionUpdate": "terminal_output_chunk", "terminalId": "t", "data": "?" }),
        ),
        update(
            "s",
            json!({ "sessionUpdate": "plan_update", "plan": { "type": "markdown" } }),
        ),
        update("s", json!({ "sessionUpdate": "state_update" })),
    ] {
        assert!(bridge.agent_says(broken.clone()).is_empty(), "{broken}");
    }
}

#[test]
fn a_cleared_or_unknown_tool_call_field_reads_as_v1() {
    let mut bridge = opened("other");
    let mut tell = |fields: Value| {
        let mut call = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t" });
        call.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        bridge.agent_says(update("s", call))[0]["params"]["update"].clone()
    };
    let text =
        |text: &str| json!({ "type": "content", "content": { "type": "text", "text": text } });
    assert_eq!(
        tell(json!({ "status": "paused", "kind": "_vendor/x", "content": [text("a")] })),
        json!({
            "sessionUpdate": "tool_call", "toolCallId": "t", "title": "Tool call",
            "status": "pending", "kind": "other", "content": [text("a")],
        })
    );
    assert_eq!(
        tell(json!({
            "status": "cancelled", "content": null, "locations": null, "rawInput": null,
            "capabilities": { "cancel": {} },
        })),
        json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "t",
            "status": "failed", "content": [], "locations": [],
        })
    );
}

#[test]
fn a_content_chunk_sends_the_whole_content_again() {
    let mut bridge = opened("other");
    let text =
        |text: &str| json!({ "type": "content", "content": { "type": "text", "text": text } });
    let call = json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "t", "content": [text("a")],
    });
    bridge.agent_says(update("s", call));
    for (added, whole) in [("b", vec!["a", "b"]), ("c", vec!["a", "b", "c"])] {
        let chunk = json!({
            "sessionUpdate": "tool_call_content_chunk", "toolCallId": "t", "content": text(added),
        });
        let whole: Vec<Value> = whole.into_iter().map(text).collect();
        assert_eq!(
            bridge.agent_says(update("s", chunk)),
            [update(
                "s",
                json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": "t", "content": whole,
                })
            )]
        );
    }
}

#[test]
fn a_permission_without_a_tool_call_still_says_what_it_asks() {
    let mut bridge = opened("other");
    let options = json!([{ "optionId": "y", "name": "Yes", "kind": "allow_once" }]);
    let mut ask = |more: Value| {
        let mut params = json!({ "sessionId": "s", "title": "Go on?", "options": options });
        params
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let told = bridge.agent_says(request(9, "session/request_permission", params));
        assert_eq!(told[0]["params"]["options"], options);
        told[0]["params"]["toolCall"].clone()
    };
    assert_eq!(
        ask(json!({ "description": "It costs money" })),
        json!({
            "toolCallId": "permission", "title": "Go on?", "status": "pending",
            "content": [{ "type": "content", "content": { "type": "text", "text": "It costs money" } }],
        })
    );
    let run = json!({ "type": "command", "command": "ls", "cwd": "/w", "toolCallId": "t" });
    assert_eq!(
        ask(json!({ "subject": run })),
        json!({
            "toolCallId": "t", "title": "ls", "status": "pending", "kind": "execute",
            "rawInput": { "command": "ls", "cwd": "/w" },
        })
    );
}

/// The host lets "other" run by itself in places, so only the agent may say it.
#[test]
fn a_permission_does_not_make_up_the_kind_of_its_tool() {
    let asked = |kind: Value| {
        let subject =
            json!({ "type": "tool_call", "toolCall": { "toolCallId": "t", "kind": kind } });
        let params = json!({ "sessionId": "s", "title": "?", "subject": subject, "options": [] });
        let told = opened("other").agent_says(request(9, "session/request_permission", params));
        told[0]["params"]["toolCall"].get("kind").cloned()
    };
    assert_eq!(asked(json!(null)), None);
    assert_eq!(asked(json!("_vendor/x")), None);
    assert_eq!(asked(json!("other")), Some(json!("other")));
    assert_eq!(asked(json!("edit")), Some(json!("edit")));
}

/// The host decides by this name whether a tool may run without asking.
#[test]
fn a_permission_names_the_tool_of_claude_as_v1_does() {
    let call = json!({
        "toolCallId": "t", "name": "Write", "title": "Write a", "kind": "edit",
        "_meta": { "claudeCode": { "parentToolUseId": "p" } },
    });
    let subject = json!({ "type": "tool_call", "toolCall": call });
    let params = json!({ "sessionId": "s", "title": "Write a", "subject": subject, "options": [] });
    let asked = |agent: &str| {
        let told =
            opened(agent).agent_says(request(9, "session/request_permission", params.clone()));
        told[0]["params"]["toolCall"]["_meta"].clone()
    };
    assert_eq!(
        asked(CLAUDE),
        json!({ "claudeCode": { "parentToolUseId": "p", "toolName": "Write" } })
    );
    assert_eq!(asked("other"), call["_meta"]);
}

#[test]
fn a_whole_message_after_its_chunks_adds_only_the_rest() {
    let mut bridge = opened("other");
    let mut tell = |kind: &str, content: Value| -> Vec<String> {
        let message = json!({ "sessionUpdate": kind, "messageId": "m", "content": content });
        bridge
            .agent_says(update("s", message))
            .iter()
            .map(|told| {
                assert_eq!(
                    told["params"]["update"]["sessionUpdate"],
                    "agent_message_chunk"
                );
                told["params"]["update"]["content"]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    };
    let text = |text: &str| json!({ "type": "text", "text": text });
    assert!(tell("agent_message", json!([])).is_empty());
    assert_eq!(tell("agent_message_chunk", text("one")), ["one"]);
    assert_eq!(tell("agent_message", json!([text("one two")])), [" two"]);
    assert!(tell("agent_message", json!([text("one two")])).is_empty());
    assert!(tell("agent_message", json!([text("else")])).is_empty());
}

/// Background work makes the agent idle again before it sends the whole message.
#[test]
fn a_whole_message_after_the_work_is_not_shown_twice() {
    let mut bridge = opened("other");
    let mut tell = |kind: &str, content: Value| {
        let message = json!({ "sessionUpdate": kind, "messageId": "m", "content": content });
        let told = bridge.agent_says(update("s", message));
        for state in ["running", "idle", "running", "idle"] {
            let state = json!({ "sessionUpdate": "state_update", "state": state });
            bridge.agent_says(update("s", state));
        }
        told.iter()
            .map(|told| told["params"]["update"]["content"].clone())
            .collect::<Vec<_>>()
    };
    let text = |text: &str| json!({ "type": "text", "text": text });
    assert_eq!(tell("agent_message_chunk", text("one")), [text("one")]);
    assert_eq!(
        tell("agent_message", json!([text("one two")])),
        [text(" two")]
    );
    assert!(tell("agent_message", json!([text("one two")])).is_empty());
}

#[test]
fn a_whole_message_adds_the_images_that_are_new() {
    let mut bridge = opened("other");
    let mut tell = |kind: &str, content: Value| -> Vec<Value> {
        let message = json!({ "sessionUpdate": kind, "messageId": "m", "content": content });
        let told = bridge.agent_says(update("s", message));
        told.iter()
            .map(|told| told["params"]["update"]["content"].clone())
            .collect()
    };
    let text = |text: &str| json!({ "type": "text", "text": text });
    let image = |data: &str| json!({ "type": "image", "data": data, "mimeType": "image/png" });
    tell("agent_message_chunk", text("one"));
    tell("agent_message_chunk", image("a"));
    let whole = json!([text("one"), image("a"), text(" two"), image("b")]);
    assert_eq!(
        tell("agent_message", whole.clone()),
        [text(" two"), image("b")]
    );
    assert!(tell("agent_message", whole).is_empty());
}

#[test]
fn a_checklist_is_shown_until_it_is_removed() {
    let mut bridge = opened("other");
    let entry = |content: &str, status: &str| json!({ "content": content, "priority": "_vendor/top", "status": status });
    let plan = json!({
        "type": "items", "planId": "p",
        "entries": [entry("a", "in_progress"), entry("b", "cancelled"), entry("c", "_vendor/x")],
    });
    let shown = |status: &str, content: &str| json!({ "content": content, "priority": "medium", "status": status });
    assert_eq!(
        bridge.agent_says(update(
            "s",
            json!({ "sessionUpdate": "plan_update", "plan": plan })
        )),
        [update(
            "s",
            json!({
                "sessionUpdate": "plan",
                "entries": [shown("in_progress", "a"), shown("pending", "c")],
            })
        )]
    );
    let removed = |plan: &str| {
        update(
            "s",
            json!({ "sessionUpdate": "plan_removed", "planId": plan }),
        )
    };
    assert!(bridge.agent_says(removed("another")).is_empty());
    assert_eq!(
        bridge.agent_says(removed("p")),
        [update(
            "s",
            json!({ "sessionUpdate": "plan", "entries": [] })
        )]
    );
}

#[test]
fn usage_carries_what_did_not_change() {
    let mut bridge = opened("other");
    let mut tell = |fields: Value| {
        let mut usage = json!({ "sessionUpdate": "usage_update" });
        usage
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        bridge.agent_says(update("s", usage))
    };
    assert!(
        tell(json!({ "used": 5 })).is_empty(),
        "v1 needs the size too"
    );
    let usage = json!({ "sessionUpdate": "usage_update", "used": 5, "size": 10 });
    assert_eq!(tell(json!({ "size": 10 })), [update("s", usage)]);
    assert!(tell(json!({ "used": null })).is_empty());
}
