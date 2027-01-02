use agent_client_protocol::v1::schema::{RequestPermissionRequest, SessionNotification, ToolKind};
use serde_json::{json, Value};

use super::antigravity_mcp::with_named_mcp_call;

/// A call as `agy acp` 1.6.2 sends it.
fn observed(server: &str, tool: &str) -> Value {
    let wrapped = json!({"Arguments": {"a": "b"}, "ServerName": server, "ToolName": tool});
    json!({
        "sessionUpdate": "tool_call", "toolCallId": "t1", "name": "call_mcp_tool",
        "args": wrapped, "status": "pending", "kind": "execute",
        "title": format!("MCP Tool {tool}"), "rawInput": wrapped,
    })
}

fn update(call: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "session/update",
           "params": {"sessionId": "s1", "update": call}})
}

fn request(call: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": "front:4", "method": "session/request_permission",
           "params": {"sessionId": "s1", "toolCall": call, "options": [
               {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
               {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]}})
}

fn rewritten(frame: &Value) -> Value {
    serde_json::from_str(&with_named_mcp_call(frame.to_string())).expect("json")
}

fn rewritten_call(call: Value) -> Value {
    rewritten(&update(call))["params"]["update"].take()
}

fn assert_named(call: &Value) {
    assert_eq!(call["kind"], "other");
    assert_eq!(call["title"], "mcp__troupe__troupetool");
    assert_eq!(call["rawInput"], json!({"a": "b"}));
    assert_eq!(call["toolCallId"], "t1");
}

#[test]
fn an_mcp_call_and_its_updates_get_the_usual_shape() {
    let mut call = observed("troupe", "troupetool");
    let frame = rewritten(&update(call.clone()));
    assert_named(&frame["params"]["update"]);
    assert_eq!(frame["params"]["update"]["status"], "pending");
    serde_json::from_value::<SessionNotification>(frame["params"].clone()).expect("v1 update");

    call["sessionUpdate"] = json!("tool_call_update");
    call["status"] = json!("completed");
    call["rawOutput"] = json!("ok");
    let frame = rewritten(&update(call));
    assert_named(&frame["params"]["update"]);
    assert_eq!(frame["params"]["update"]["rawOutput"], "ok");
    serde_json::from_value::<SessionNotification>(frame["params"].clone()).expect("v1 update");
}

#[test]
fn a_permission_request_for_an_mcp_call_is_no_command() {
    let sent = request(observed("troupe", "troupetool"));
    let frame = rewritten(&sent);
    assert_named(&frame["params"]["toolCall"]);
    assert_eq!(frame["id"], sent["id"]);
    assert_eq!(frame["params"]["options"], sent["params"]["options"]);
    let parsed: RequestPermissionRequest =
        serde_json::from_value(frame["params"].clone()).expect("v1 request");
    assert_eq!(parsed.tool_call.fields.kind, Some(ToolKind::Other));
}

#[test]
fn other_frames_stay_as_they_are() {
    let command = json!({"sessionUpdate": "tool_call", "toolCallId": "t2",
        "name": "run_command", "kind": "execute", "title": "echo call_mcp_tool",
        "rawInput": {"CommandLine": "echo call_mcp_tool", "ServerName": "x", "ToolName": "y"}});
    let chunk = json!({"sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "call_mcp_tool"}});
    let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {"x": "call_mcp_tool"}});
    let lines = [update(command), update(chunk), answer]
        .into_iter()
        .map(|frame| format!(" {frame}"))
        .chain(["call_mcp_tool is no json".to_string()]);
    for line in lines {
        assert_eq!(with_named_mcp_call(line.clone()), line);
    }
}

#[test]
fn a_call_without_arguments_or_name_is_still_named() {
    let mut call = observed("troupe", "troupetool");
    call["rawInput"] = json!({"ServerName": "troupe", "ToolName": "troupetool"});
    assert_eq!(rewritten_call(call)["rawInput"], json!({}));

    let mut call = observed("troupe", "troupetool");
    call["rawInput"]["Arguments"] = json!(r#"{"a":"b"}"#);
    assert_named(&rewritten_call(call));

    let mut call = observed("troupe", "troupetool");
    let fields = call.as_object_mut().unwrap();
    fields.remove("name");
    fields.remove("args");
    assert_named(&rewritten_call(call));
}

#[test]
fn a_sparse_update_keeps_what_was_said_before() {
    let call = json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1",
        "name": "call_mcp_tool", "kind": "execute", "title": "MCP Tool troupetool",
        "status": "completed"});
    assert_eq!(
        rewritten_call(call),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1",
               "name": "call_mcp_tool", "kind": "other", "status": "completed"})
    );

    let call = json!({"sessionUpdate": "tool_call", "toolCallId": "t1",
        "name": "call_mcp_tool", "kind": "execute", "title": "MCP Tool"});
    let frame = rewritten(&update(call));
    assert_eq!(frame["params"]["update"]["kind"], "other");
    serde_json::from_value::<SessionNotification>(frame["params"].clone()).expect("v1 update");
}

/// `mcp__(.+?)__(.+)` and `is_ident` of the Rune client's `tool_names.rs`.
fn as_rune_reads(title: &str) -> (String, String) {
    let rest = title.trim().strip_prefix("mcp__").expect("prefix");
    assert!(!rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']));
    let at = rest
        .char_indices()
        .skip(1)
        .map(|(at, _)| at)
        .find(|&at| rest[at..].starts_with("__") && rest.len() > at + 2)
        .expect("separator");
    let tool = &rest[at + 2..];
    assert!(tool
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    (rest[..at].to_string(), tool.to_string())
}

#[test]
fn every_emitted_name_reads_back_as_server_and_tool() {
    for (server, tool, read_server, read_tool) in [
        ("troupe", "ask_user", "troupe", "ask_user"),
        ("my_server-2", "list-issues", "my_server-2", "list-issues"),
        ("My Mail", "send", "My Mail", "send"),
        ("_hidden", "_run", "_hidden", "_run"),
        ("a__b", "run", "a_b", "run"),
        ("a___b", "run", "a_b", "run"),
        ("tail_", "run", "tail-", "run"),
        ("_", "run", "-", "run"),
        ("two\nlines", "files.read", "two_lines", "files_read"),
        ("github", "get issue\n", "github", "get_issue"),
    ] {
        let call = rewritten_call(observed(server, tool));
        let title = call["title"].as_str().unwrap();
        assert_eq!(
            as_rune_reads(title),
            (read_server.to_string(), read_tool.to_string()),
            "{title}"
        );
        assert_eq!(
            crate::crew::approvals::mcp_server(title).as_deref(),
            Some(read_server),
            "{title}"
        );
    }
}
