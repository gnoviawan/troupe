//! The visible-row report names the Markdown parents inside an open Activity row. A folded
//! Activity row names only itself, so a table Download menu opened from its narration closes.

use model::acp::types::{ChatMessage, Object};
use serde_json::json;

use super::timeline::rows;
use super::visible_row_keys;

fn message(id: &str, role: &str, text: &str, seq: f64, ts: f64) -> ChatMessage {
    serde_json::from_value(json!({
        "id": id, "role": role, "streaming": false, "timestamp": ts, "seq": seq,
        "blocks": [{ "type": "text", "text": text }],
    }))
    .unwrap()
}

fn tool(id: &str, seq: f64, ts: f64) -> Object {
    serde_json::from_value(json!({ "toolCallId": id, "title": id, "status": "completed", "seq": seq, "timestamp": ts })).unwrap()
}

#[test]
fn an_activity_row_reports_its_narration_and_thought_keys() {
    let messages = [
        message("u1", "user", "How?", 1.0, 1_000.0),
        message("t1", "thought", "Read the router.", 2.0, 2_000.0),
        message("a1", "agent", "| A |\n| - |\n| 1 |", 4.0, 4_000.0),
        message("a2", "agent", "## Answer", 6.0, 13_000.0),
    ];
    let tools = [tool("read", 3.0, 3_000.0), tool("grep", 5.0, 9_000.0)];
    let out = rows(&messages, &tools, &[], false);
    let open = vec![true; out.len()];
    assert_eq!(visible_row_keys(&out, 1..2, &messages, &open), ["activity:u1", "thought-t1", "a1"]);
    assert_eq!(visible_row_keys(&out, 2..3, &messages, &open), ["a2"], "a reply row names only itself");
    assert!(visible_row_keys(&out, 5..9, &messages, &open).is_empty(), "a range past the rows names nothing");
    let mut folded = open;
    folded[1] = false;
    assert_eq!(visible_row_keys(&out, 1..2, &messages, &folded), ["activity:u1"], "a folded turn hides its narration");
}
