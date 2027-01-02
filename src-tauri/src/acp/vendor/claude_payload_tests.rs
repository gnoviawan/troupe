use serde_json::{json, Value};

use super::*;

fn hook(tool: &str, response: Value) -> Value {
    json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t",
        "_meta": { "claudeCode": { "toolName": tool, "toolResponse": response } } })
}

fn response(update: &Value) -> &Value {
    &update["_meta"]["claudeCode"]["toolResponse"]
}

fn image(data: &str) -> Value {
    json!({ "type": "content", "content": { "type": "image", "data": data, "mimeType": "image/png" } })
}

fn text(text: &str) -> Value {
    json!({ "type": "content", "content": { "type": "text", "text": text } })
}

#[test]
fn a_read_file_loses_its_copies() {
    let mut payloads = Payloads::default();
    let mut read = hook(
        "Read",
        json!({ "type": "text", "file": { "filePath": "/a", "content": "hi", "numLines": 1 } }),
    );
    assert!(payloads.trim(&mut read));
    assert_eq!(
        response(&read),
        &json!({ "type": "text", "file": { "filePath": "/a", "numLines": 1 } })
    );

    let mut result = json!({ "toolCallId": "t", "status": "completed", "rawOutput": "1\thi",
        "_meta": { "claudeCode": { "toolName": "Read" } }, "content": [text("```\n1\thi\n```")] });
    assert!(payloads.trim(&mut result));
    assert!(result.get("rawOutput").is_none());

    let mut pdf = json!({ "toolCallId": "p", "rawOutput": [{ "type": "document", "source": { "type": "base64", "data": "JVBER" } }],
        "content": [text("[document: application/pdf, 4 B]")] });
    assert!(payloads.trim(&mut pdf));
    assert_eq!(pdf["rawOutput"][0]["source"], json!({ "type": "base64" }));
}

#[test]
fn an_edit_loses_its_copies_only_when_a_diff_was_shown() {
    let body = json!({ "filePath": "/a", "content": "new", "originalFile": "old", "structuredPatch": [], "userModified": false });
    let mut payloads = Payloads::default();
    let mut alone = hook("Write", body.clone());
    assert!(!payloads.trim(&mut alone));
    assert_eq!(response(&alone), &body);

    let mut shown = json!({ "toolCallId": "t", "content": [{ "type": "diff", "path": "/a", "newText": "new" }] });
    assert!(!payloads.trim(&mut shown));
    let mut edit = hook("Write", body);
    assert!(payloads.trim(&mut edit));
    assert_eq!(
        response(&edit),
        &json!({ "filePath": "/a", "userModified": false })
    );
}

#[test]
fn what_the_host_and_clients_read_stays() {
    let mut payloads = Payloads::default();
    let mut launch = hook(
        "Agent",
        json!({ "status": "async_launched", "isAsync": true, "outputFile": "/o",
        "totalTokens": 5, "content": [{ "type": "text", "text": "ok" }] }),
    );
    let before = launch.clone();
    assert!(!payloads.trim(&mut launch));
    assert_eq!(launch, before);

    let mut mcp = json!({ "toolCallId": "m", "rawOutput": "{\"runId\":\"r\"}",
        "_meta": { "claudeCode": { "toolName": "mcp__troupe__subagent_start" } }, "content": [text("{\"runId\":\"r\"}")] });
    assert!(!payloads.trim(&mut mcp));

    let mut only_raw = json!({ "toolCallId": "x", "rawOutput": [{ "type": "image", "source": { "data": "AAAA" } }] });
    assert!(!payloads.trim(&mut only_raw));
}

#[test]
fn mcp_images_travel_once_and_large_ones_are_marked() {
    let mut payloads = Payloads::default();
    let big = "A".repeat(LARGE_IMAGE + 1);
    let mut shot = hook(
        "mcp__browser__shot",
        json!([{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": big } }]),
    );
    assert!(payloads.trim(&mut shot));
    assert_eq!(
        response(&shot)[0]["source"],
        json!({ "type": "base64", "media_type": "image/png" })
    );

    let mut result = json!({ "toolCallId": "t", "content": [image(&big), image("AAAA")],
        "rawOutput": [{ "type": "image", "source": { "type": "base64", "data": big } }] });
    assert!(payloads.trim(&mut result));
    assert_eq!(result["content"][0]["content"]["_meta"][KEEP_IMAGE], true);
    assert!(result["content"][1]["content"].get("_meta").is_none());
    assert_eq!(
        result["rawOutput"][0]["source"],
        json!({ "type": "base64" })
    );
}
