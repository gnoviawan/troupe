#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which addresses count as opened, by the events of an agent's tools.

use serde_json::json;

use super::*;

fn event(type_: &'static str, key: &str, tool: Value) -> AcpEvent {
    AcpEvent {
        sid: Some("chat".to_string()),
        type_,
        payload: json!({ key: tool }),
    }
}

/// The addresses are seen in the chat of a member.
fn begins(opened: &Opened, tool: Value) {
    let event = event(events::EVENT_TOOL_CALL, "toolCall", tool);
    opened.hears("chat", &event, || true);
}

fn goes_on(opened: &Opened, tool: Value) {
    let event = event(events::EVENT_TOOL_CALL_UPDATE, "update", tool);
    opened.hears("chat", &event, || true);
}

fn has(opened: &Opened, address: &str) -> bool {
    let written = addresses(address);
    opened.has("chat", written.first().expect("an address"), 0)
}

fn answers(text: &str) -> Value {
    json!([{ "type": "content", "content": { "type": "text", "text": text } }])
}

#[test]
fn an_address_counts_once_the_tool_that_opened_it_is_done() {
    let opened = Opened::default();
    begins(
        &opened,
        json!({ "toolCallId": "1", "kind": "fetch", "title": "Fetch", "rawInput": {} }),
    );
    goes_on(
        &opened,
        json!({ "toolCallId": "1", "rawInput": { "url": "https://gayo.example/prices" } }),
    );
    assert!(!has(&opened, "https://gayo.example/prices"));
    goes_on(
        &opened,
        json!({ "toolCallId": "1", "status": "completed",
                "content": answers("Also at [Bener](https://bener.example/a_(1)).") }),
    );
    assert!(has(&opened, "https://gayo.example/prices"));
    assert!(has(&opened, "https://bener.example/a_(1)"));
    assert!(!has(&opened, "https://bener.example/b"));
    let written = "gayo.example/prices";
    assert!(!opened.has("another chat", written, 0));
    let later = now_ms() + 60_000;
    assert!(!opened.has("chat", written, later), "opened before that");
}

#[test]
fn a_tool_that_failed_opened_nothing() {
    let opened = Opened::default();
    let call = json!({ "toolCallId": "1", "kind": "fetch", "rawInput": { "url": "https://gayo.example" } });
    begins(&opened, call);
    goes_on(&opened, json!({ "toolCallId": "1", "status": "failed" }));
    assert!(!has(&opened, "https://gayo.example"));
}

/// Codex says of an app's tool that it runs a command.
#[test]
fn an_app_and_a_command_that_opens_pages_count() {
    let opened = Opened::default();
    for tool in [
        json!({ "toolCallId": "1", "title": "mcp__shop__get", "status": "completed",
                "rawOutput": { "items": [{ "page": "https://shop.example/7" }] } }),
        json!({ "toolCallId": "2", "kind": "execute", "title": "mcp.shop.get", "status": "completed",
                "rawInput": { "server": "shop", "tool": "get", "arguments": { "url": "https://shop.example/8" } },
                "rawOutput": "https://shop.example/9" }),
        json!({ "toolCallId": "3", "kind": "execute", "title": "curl", "status": "completed",
                "rawInput": { "command": ["sh", "-c", "curl -s https://shop.example/10"] } }),
        json!({ "toolCallId": "4", "title": "mcp__troupe__browser", "status": "completed",
                "rawInput": { "url": "https://shop.example/11" } }),
    ] {
        begins(&opened, tool);
    }
    for page in 7..=11 {
        assert!(
            has(&opened, &format!("https://shop.example/{page}")),
            "{page}"
        );
    }
}

/// What the member wrote itself is no proof of it.
#[test]
fn a_text_that_an_ai_wrote_opens_nothing() {
    let opened = Opened::default();
    let made_up = "https://made-up.example";
    for tool in [
        json!({ "toolCallId": "1", "kind": "execute", "status": "completed",
                "rawInput": { "command": format!("echo {made_up}") }, "rawOutput": made_up }),
        json!({ "toolCallId": "2", "kind": "edit", "status": "completed",
                "rawInput": { "content": made_up }, "content": answers(made_up) }),
        json!({ "toolCallId": "3", "kind": "read", "status": "completed", "rawOutput": made_up }),
        json!({ "toolCallId": "4", "title": "mcp__mail__send", "status": "completed",
                "rawInput": { "body": made_up } }),
        json!({ "toolCallId": "5", "title": "mcp__troupe__crew_until_done", "status": "completed",
                "rawInput": { "parts": [{ "proof": made_up }] }, "rawOutput": made_up }),
        json!({ "toolCallId": "6", "kind": "execute", "title": "mcp.troupe.read_chat",
                "status": "completed", "rawInput": { "server": "troupe", "tool": "read_chat" },
                "rawOutput": made_up }),
        json!({ "toolCallId": "7", "title": "Look it up", "status": "completed",
                "_meta": { "claudeCode": { "toolName": "mcp__troupe__subagent_wait" } },
                "rawOutput": made_up }),
    ] {
        begins(&opened, tool);
        assert!(!has(&opened, made_up));
    }
}

#[test]
fn a_chat_that_is_no_members_is_not_remembered() {
    let opened = Opened::default();
    let tool = json!({ "toolCallId": "1", "kind": "fetch", "status": "completed",
                       "rawInput": { "url": "https://gayo.example" } });
    let event = event(events::EVENT_TOOL_CALL, "toolCall", tool);
    opened.hears("chat", &event, || false);
    assert!(!has(&opened, "https://gayo.example"));
}

#[test]
fn the_newest_addresses_stay_when_there_are_too_many() {
    let opened = Opened::default();
    let page = |id: usize| format!("https://gayo.example/{id}");
    for id in 0..=MAX_ADDRESSES {
        let tool = json!({ "toolCallId": id.to_string(), "kind": "fetch", "status": "completed",
                           "rawInput": { "url": page(id) } });
        opened.hears_tool("chat", &tool, true, id as u64);
    }
    assert!(!has(&opened, &page(0)));
    assert!(has(&opened, &page(MAX_ADDRESSES)));
}

#[test]
fn one_address_written_in_other_ways_is_the_same() {
    for text in [
        "https://Gayo.example/Prices",
        "see HTTP://gayo.example/Prices/.",
        "(https://gayo.example/Prices#today)",
        "**https://gayo.example/Prices**, checked",
    ] {
        assert_eq!(addresses(text), ["gayo.example/Prices"], "{text}");
    }
    assert_eq!(
        addresses("https://a.example/x_(y) and <http://b.example?q=1>"),
        ["a.example/x_(y)", "b.example?q=1"]
    );
    for text in ["ftp://a.example", "file:///home/a", "https://", "a.example"] {
        assert_eq!(addresses(text), Vec::<String>::new(), "{text}");
    }
}
