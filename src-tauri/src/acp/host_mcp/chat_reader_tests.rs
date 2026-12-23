use serde_json::{json, Value};

use super::{last_reply, turn_reply};
use crate::acp::host_mcp::gateway_harness::Harness;
use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};

fn record(session_id: &str, seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_762_596_000_000 + seq * 1000,
        payload,
    }
}

fn prompt(session: &str, seq: u64, text: &str) -> PersistedEventRecord {
    record(
        session,
        seq,
        "user_prompt",
        json!({ "content": [{ "type": "text", "text": text }] }),
    )
}

fn reply(session: &str, seq: u64, text: &str) -> PersistedEventRecord {
    record(
        session,
        seq,
        "message_chunk",
        json!({ "role": "agent", "content": { "type": "text", "text": text } }),
    )
}

fn switch(session: &str, seq: u64, to: &str) -> PersistedEventRecord {
    record(
        session,
        seq,
        "agent_switch",
        json!({ "fromConfigId": "x", "toConfigId": "y", "newSessionId": to }),
    )
}

#[test]
fn a_switched_chat_keeps_the_earlier_reply_until_the_new_agent_answers() {
    let (harness, _) = Harness::new(&[("chat-b", Some("p")), ("chat-c", Some("p"))]);
    let persistence = harness.persistence();
    for event in [
        prompt("chat-b", 1, "Fix the test."),
        reply("chat-b", 2, "First answer."),
        switch("chat-b", 3, "chat-c"),
        // The linked chat holds only its handoff prompt so far.
        prompt("chat-c", 1, "# Conversation handoff\n\nsummary"),
    ] {
        persistence.enqueue_event(event).unwrap();
    }
    harness.runtime.block_on(async {
        persistence.flush_session("chat-b").await.unwrap();
        persistence.flush_session("chat-c").await.unwrap();
        assert_eq!(
            last_reply(persistence, "chat-b").await.unwrap().as_deref(),
            Some("First answer.")
        );

        persistence
            .enqueue_event(reply("chat-c", 2, "Continuing here."))
            .unwrap();
        persistence.flush_session("chat-c").await.unwrap();
        assert_eq!(
            last_reply(persistence, "chat-b").await.unwrap().as_deref(),
            Some("Continuing here."),
            "once the new agent answers, its reply is the newest"
        );
    });
}

#[test]
fn an_unreadable_linked_chat_stops_the_walk_at_the_last_good_reply() {
    let (harness, _) = Harness::new(&[("chat-b", Some("p"))]);
    let persistence = harness.persistence();
    for event in [
        prompt("chat-b", 1, "Fix the test."),
        reply("chat-b", 2, "First answer."),
        switch("chat-b", 3, "chat-missing"),
    ] {
        persistence.enqueue_event(event).unwrap();
    }
    harness.runtime.block_on(async {
        persistence.flush_session("chat-b").await.unwrap();
        assert_eq!(
            last_reply(persistence, "chat-b").await.unwrap().as_deref(),
            Some("First answer.")
        );
    });
}

fn turn(session: &str, seq: u64, turn_id: &str) -> PersistedEventRecord {
    record(
        session,
        seq,
        "user_prompt",
        json!({ "turnId": turn_id, "content": [{ "type": "text", "text": "go" }] }),
    )
}

#[test]
fn a_turns_reply_is_never_another_turns() {
    let (harness, _) = Harness::new(&[("chat-t", Some("p"))]);
    let persistence = harness.persistence();
    for event in [
        turn("chat-t", 1, "turn-1"),
        reply("chat-t", 2, "First answer."),
        // Ended without a word.
        turn("chat-t", 3, "turn-2"),
        turn("chat-t", 4, "turn-3"),
        reply("chat-t", 5, "Third answer."),
    ] {
        persistence.enqueue_event(event).unwrap();
    }
    harness.runtime.block_on(async {
        for (turn_id, expected) in [
            ("turn-1", Some("First answer.")),
            ("turn-2", None),
            ("turn-3", Some("Third answer.")),
            ("turn-unknown", None),
        ] {
            let said = turn_reply(persistence, "chat-t", turn_id.to_string())
                .await
                .unwrap();
            assert_eq!(said.as_deref(), expected, "{turn_id}");
        }
    });
}
