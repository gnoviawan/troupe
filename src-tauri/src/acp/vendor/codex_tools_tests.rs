use agent_client_protocol::v1::schema::ToolCallContent;

use super::*;

fn started() -> Value {
    json!({ "sessionUpdate": "tool_call", "toolCallId": "call_1", "kind": "execute",
        "title": "troupe: ask_user", "status": "in_progress",
        "rawInput": { "server": "troupe", "tool": "ask_user", "arguments": { "question": "Which?" } },
        "_meta": { "is_mcp_tool_call": true } })
}

fn ended(status: &str, output: Value) -> Value {
    json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call_1",
        "status": status, "rawOutput": output })
}

fn approval() -> Value {
    json!({ "sessionId": "s", "_meta": { "is_mcp_tool_approval": true },
        "toolCall": { "toolCallId": "call_1", "kind": "execute", "status": "pending" },
        "options": [] })
}

#[test]
fn an_mcp_call_is_of_kind_other() {
    let mut calls = Calls::default();
    let mut call = started();
    assert!(calls.is_mcp("s", &call));
    calls.update("s", &mut call);
    let mut want = started();
    want["kind"] = json!("other");
    assert_eq!(call, want);
}

#[test]
fn other_calls_are_no_mcp_calls() {
    let calls = Calls::default();
    for call in [
        json!({ "sessionUpdate": "tool_call", "toolCallId": "a", "kind": "execute",
            "rawInput": { "command": "ls", "cwd": "/" } }),
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "rawOutput": "out" }),
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a",
            "rawOutput": { "action": "accept" } }),
        json!({ "sessionUpdate": "tool_call", "toolCallId": "a", "kind": "execute",
            "rawInput": { "arguments": {} } }),
    ] {
        assert!(!calls.is_mcp("s", &call), "{call}");
    }
}

#[test]
fn the_result_and_the_error_become_content() {
    let mut calls = Calls::default();
    calls.update("s", &mut started());
    let raw = json!({ "result": { "content": [{ "type": "text", "text": "3 hits" }],
        "structuredContent": { "hits": 3 }, "_meta": null }, "error": null });
    let mut done = ended("completed", raw.clone());
    assert!(calls.is_mcp("s", &done));
    calls.update("s", &mut done);
    assert_eq!(done["content"], json!([text_content("3 hits")]));
    assert_eq!(done["rawOutput"], raw);

    let mut failed = ended(
        "failed",
        json!({ "result": null, "error": { "message": "boom" } }),
    );
    assert!(calls.is_mcp("s", &failed), "known by its shape alone");
    calls.update("s", &mut failed);
    assert_eq!(failed["content"], json!([text_content("boom")]));

    let mut only = ended(
        "completed",
        json!({ "result": { "content": [], "structuredContent": { "hits": 3 } }, "error": null }),
    );
    calls.update("s", &mut only);
    assert_eq!(
        only["content"],
        json!([text_content("{\n  \"hits\": 3\n}")])
    );
}

#[test]
fn every_copied_block_is_valid_acp() {
    let raw = json!({ "error": null, "result": { "content": [
        { "type": "text", "text": "t", "annotations": { "audience": ["user"] }, "_meta": 3 },
        { "type": "text", "text": "" },
        { "type": "image", "data": "aGk=", "mimeType": "image/png" },
        { "type": "image", "data": 5 },
        { "type": "audio", "data": "aGk=", "mimeType": "audio/wav" },
        { "type": "resource_link", "uri": "file:///a", "name": "a", "size": 4, "icons": [], "mimeType": null },
        { "type": "resource", "resource": { "uri": "file:///a", "text": "body" } },
        { "type": "resource", "resource": { "uri": "file:///b", "blob": "aGk=", "mimeType": "x/y" } },
        { "type": "resource", "resource": {} },
        { "type": "hologram" },
        "junk",
    ] } });
    let content = output(&raw);
    assert_eq!(content.len(), 6);
    for item in content {
        serde_json::from_value::<ToolCallContent>(item.clone())
            .unwrap_or_else(|e| panic!("{e}: {item}"));
    }
}

#[test]
fn content_the_agent_sent_stays() {
    let mut call = ended(
        "completed",
        json!({ "result": null, "error": { "message": "x" } }),
    );
    call["content"] = json!([text_content("own")]);
    Calls::default().update("s", &mut call);
    assert_eq!(call["content"], json!([text_content("own")]));
}

#[test]
fn the_title_of_older_adapters_is_made_readable() {
    let mut call = started();
    call["title"] = json!("mcp.troupe.ask_user");
    Calls::default().update("s", &mut call);
    assert_eq!(call["title"], "troupe: ask_user");
}

#[test]
fn an_approval_says_what_it_is_about() {
    let mut calls = Calls::default();
    calls.update("s", &mut started());
    let mut params = approval();
    assert!(calls.asks_for_mcp(&params));
    calls.describe(&mut params, true);
    assert_eq!(
        params["toolCall"],
        json!({ "toolCallId": "call_1", "kind": "other", "status": "pending",
            "title": "troupe: ask_user", "rawInput": started()["rawInput"],
            "content": [text_content("{\n  \"question\": \"Which?\"\n}")] })
    );
}

#[test]
fn an_approval_of_an_unknown_call_still_changes_kind() {
    let calls = Calls::default();
    let mut params = approval();
    calls.describe(&mut params, true);
    assert_eq!(
        params["toolCall"],
        json!({ "toolCallId": "call_1", "kind": "other", "status": "pending" })
    );
}

#[test]
fn an_edit_approval_lists_its_files() {
    let mut params = json!({ "sessionId": "s", "toolCall": { "toolCallId": "e",
        "title": "Edit files", "kind": "edit", "status": "pending",
        "locations": [{ "path": "/w/a" }, { "path": "/w/b" }] } });
    let calls = Calls::default();
    assert!(!calls.asks_for_mcp(&params));
    calls.describe(&mut params, false);
    assert_eq!(
        params["toolCall"]["content"],
        json!([text_content("/w/a\n/w/b")])
    );

    let command = json!({ "sessionId": "s", "toolCall": { "toolCallId": "c", "kind": "execute",
        "locations": [{ "path": "/w/a" }], "rawInput": { "command": "ls" } } });
    let mut same = command.clone();
    calls.describe(&mut same, false);
    assert_eq!(same, command);
}

#[test]
fn calls_are_kept_per_session_and_bounded() {
    let mut calls = Calls::default();
    calls.update("s", &mut started());
    let mut other = approval();
    other["sessionId"] = json!("t");
    calls.describe(&mut other, true);
    assert!(other["toolCall"]["title"].is_null());

    for n in 0..MAX_TRACKED_CALLS + 5 {
        let mut call = started();
        call["toolCallId"] = json!(n.to_string());
        calls.update("s", &mut call);
    }
    assert_eq!(calls.seen.len(), MAX_TRACKED_CALLS);
    calls.forget("s");
    assert!(calls.seen.is_empty() && calls.order.is_empty());
}
