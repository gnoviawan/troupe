use serde_json::json;

use super::*;

fn message(seq: u64, role: &'static str, text: &str) -> MaterializedChatMessage {
    MaterializedChatMessage {
        id: format!("m{seq}"),
        role,
        blocks: vec![json!({ "type": "text", "text": text })],
        streaming: false,
        timestamp: seq,
        seq,
        handoff_boundary: false,
        steered: false,
        origin: None,
        via: None,
        knows: None,
        turn_usage: None,
        message_id: None,
    }
}

fn tool(seq: u64, id: &str, kind: &str, title: &str) -> MaterializedToolCallSummary {
    MaterializedToolCallSummary {
        tool_call_id: id.into(),
        kind: kind.into(),
        status: Some("completed".into()),
        locations: Vec::new(),
        diff_stat: None,
        title: Some(title.into()),
        content: None,
        subagent_messages: Vec::new(),
        seq,
        timestamp: seq,
        meta: None,
        restored_summary: false,
    }
}

#[test]
fn an_empty_chat_has_no_summary() {
    assert_eq!(summary(&[], &[]), None);
    assert_eq!(summary(&[message(1, "thought", "hm")], &[]), None);
    assert_eq!(
        summary(&[], &[tool(1, "troupe-trace:info:1", "other", "x")]),
        None
    );
}

#[test]
fn the_summary_has_the_shape_of_a_handoff() {
    let messages = [
        message(1, "user", "fix\nthe  bug"),
        message(2, "thought", "hm"),
        message(4, "agent", "done"),
    ];
    let tools = [tool(3, "t1", "execute", "cargo test")];
    assert_eq!(
        summary(&messages, &tools).unwrap(),
        "# Conversation handoff\n\nYou are taking over a conversation previously handled by OpenCode. Summary of the prior conversation:\n\nUser: fix the bug\n- Ran cargo test\nAgent: done"
    );
}

#[test]
fn a_long_chat_keeps_its_start_and_its_end() {
    let long = "x".repeat(500);
    let messages: Vec<_> = (0..40)
        .flat_map(|n| {
            [
                message(n * 2, "user", &format!("ask {n} {long}")),
                message(n * 2 + 1, "agent", &format!("said {n} {long}")),
            ]
        })
        .collect();
    let text = summary(&messages, &[]).unwrap();
    assert!(text.contains("User: ask 0 "));
    assert!(text.contains("[… 27 earlier turns omitted …]"));
    assert!(text.contains(TRUNCATED));
    assert!(text.contains("Agent: said 39 "));
    assert!(len(&text) < MAX_BODY + 200);
}
