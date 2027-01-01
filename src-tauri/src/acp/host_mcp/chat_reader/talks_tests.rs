#![allow(clippy::unwrap_used)]
//! A chat, one prompt and its answer at a time.

use serde_json::json;
use troupe_protocol::ws::written_by_ai;

use super::*;
use crate::acp::host_mcp::gateway_harness::Harness;
use crate::acp::session_persistence::SESSION_SCHEMA_VERSION;

fn record(seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "chat-t".to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_000 + seq,
        payload,
    }
}

fn said(seq: u64, text: &str, message: &str) -> PersistedEventRecord {
    let content = json!({ "type": "text", "text": text });
    let payload = json!({ "role": "agent", "content": content, "messageId": message });
    record(seq, "message_chunk", payload)
}

#[test]
fn each_prompt_has_the_last_answer_before_the_next_one() {
    let (harness, _) = Harness::new(&[("chat-t", None)]);
    let persistence = harness.persistence();
    let words = |text: &str| json!([{ "type": "text", "text": text }]);
    let sent = json!({
        "content": words("Count"), "turnId": "crew-1", "origin": { "kind": "group", "id": "shop" }
    });
    for event in [
        record(1, "user_prompt", json!({ "content": words("Hi") })),
        said(2, "Let me look.", "a"),
        record(
            3,
            "tool_call",
            json!({ "toolCall": { "toolCallId": "t", "status": "completed" } }),
        ),
        said(4, "Hello.", "b"),
        record(5, "user_prompt", sent),
    ] {
        persistence.enqueue_event(event).unwrap();
    }
    let read = |chat: &'static str| harness.runtime.block_on(talks(persistence, chat));
    let first = Talk {
        seq: 1,
        turn: None,
        origin: None,
        at: 1_001,
        asked: "Hi".to_string(),
        is_by_ai: false,
        said: Some("Hello.".to_string()),
    };
    let second = Talk {
        seq: 5,
        turn: Some("crew-1".to_string()),
        origin: Some("group".to_string()),
        at: 1_005,
        asked: "Count".to_string(),
        is_by_ai: false,
        said: None,
    };
    assert_eq!(read("chat-t").unwrap(), [first, second]);
    assert!(matches!(read("nowhere"), Err(ReadChatError::NotFound)));
}

/// What was asked is the last thing the user sent, and the mark is that one's.
#[test]
fn a_talk_says_whether_an_ai_wrote_what_was_asked() {
    let (harness, _) = Harness::new(&[("chat-t", None)]);
    let persistence = harness.persistence();
    let typed = |text: &str| json!({ "content": [{ "type": "text", "text": text }] });
    let pressed = |text: &str| json!({ "content": [written_by_ai(text)] });
    for event in [
        record(1, "user_prompt", pressed("Pay it")),
        record(2, "user_prompt", typed("Look for it")),
        record(3, "user_steer", pressed("Look at the first")),
        record(4, "user_prompt", pressed("Show it")),
        record(5, "user_steer", typed("In blue")),
    ] {
        persistence.enqueue_event(event).unwrap();
    }
    let talks = harness.runtime.block_on(talks(persistence, "chat-t"));
    let talks = talks.unwrap().into_iter();
    let asked: Vec<_> = talks.map(|talk| (talk.asked, talk.is_by_ai)).collect();
    let of = |text: &str, is_by_ai: bool| (text.to_string(), is_by_ai);
    assert_eq!(
        asked,
        [
            of("Pay it", true),
            of("Look at the first", true),
            of("In blue", false)
        ]
    );
}
