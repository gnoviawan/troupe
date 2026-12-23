//! Differential property test for the session index's message count (#3012, P1.3ah), from
//! fd43c8566 (#844c): `message_count` counted every non-tool record, so usage, plan and mode
//! updates pushed the index above the materialized transcript's `messages.len()`. The writer
//! and the heal now count with `fold_step`, which mirrors `fold_session_records`, so the two
//! counts must agree.
//!
//! Random logs mix every record kind the fold looks at:
//! - user prompts, plain or carrying a handoff preamble (with a draft, without one, or a draft
//!   that is blank), and steers;
//! - agent and thought chunks with text, empty text, an image, a resource link or no content,
//!   some from a subagent;
//! - tool calls and updates, completed, cancelled and interrupted turns, agent switches, and
//!   plan updates.
//!
//! `fold_counts` gets them shuffled, as it sorts by seq itself. Its `message_count` must equal
//! the length of `fold_session_records` over the seq-sorted log, and its `tool_count` must
//! equal the number of tool calls and tool call updates.
//!
//! Chunk content always carries a `type` here. A chunk whose content has no `type` (or isn't an
//! object) is counted differently by the two folds: #3379, pinned by the ignored test below.

use proptest::prelude::*;
use serde_json::{json, Value};

use super::normalize::fold_counts;
use super::{PersistedEventRecord, SESSION_SCHEMA_VERSION};
use crate::acp::session_payload::fold_session_records;

fn record(seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "sess-fold-count".to_owned(),
        seq,
        type_: type_.to_owned(),
        recorded_at: seq,
        payload,
    }
}

fn prompt_text() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => Just("hello".to_owned()),
        1 => Just("# Conversation handoff\n\nthe summary".to_owned()),
        1 => Just("# Conversation handoff\n\nthe summary\n\n---\n\nthe draft".to_owned()),
        1 => Just("# Conversation handoff\n\nthe summary\n\n---\n\n   ".to_owned()),
        1 => Just(String::new()),
    ]
}

fn chunk_content() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => Just(json!({ "type": "text", "text": "words" })),
        2 => Just(json!({ "type": "text", "text": "" })),
        1 => Just(json!({ "type": "text" })),
        1 => Just(json!({ "type": "image", "data": "x", "mimeType": "image/png" })),
        1 => Just(json!({ "type": "resource_link", "uri": "file:///a", "name": "a" })),
        1 => Just(Value::Null),
    ]
}

/// One record's type and payload.
fn event() -> impl Strategy<Value = (&'static str, Value)> {
    let role = prop_oneof![Just("agent"), Just("thought")];
    prop_oneof![
        3 => (prompt_text(), any::<bool>()).prop_map(|(text, image)| {
            let mut content = vec![json!({ "type": "text", "text": text })];
            if image {
                content.push(json!({ "type": "image", "data": "x", "mimeType": "image/png" }));
            }
            ("user_prompt", json!({ "content": content }))
        }),
        1 => Just(("user_steer", json!({ "content": [{ "type": "text", "text": "steer" }] }))),
        8 => (role, chunk_content(), proptest::option::weighted(0.15, Just("call-1"))).prop_map(
            |(role, content, parent)| {
                let mut payload = json!({ "role": role, "content": content });
                if let Some(parent) = parent {
                    payload["parentToolCallId"] = json!(parent);
                }
                ("message_chunk", payload)
            }
        ),
        2 => Just(("tool_call", json!({ "toolCallId": "call-1" }))),
        2 => Just(("tool_call_update", json!({ "toolCallId": "call-1" }))),
        2 => prop_oneof![Just("end_turn"), Just("cancelled"), Just("interrupted")]
            .prop_map(|reason| ("prompt_complete", json!({ "stopReason": reason }))),
        1 => Just(("agent_switch", json!({ "fromConfigId": "a", "toConfigId": "b" }))),
        1 => Just(("plan_update", json!({ "entries": [] }))),
    ]
}

fn log() -> impl Strategy<Value = (Vec<PersistedEventRecord>, Vec<PersistedEventRecord>)> {
    proptest::collection::vec(event(), 0..30)
        .prop_map(|events| {
            events
                .into_iter()
                .enumerate()
                .map(|(i, (type_, payload))| record(i as u64 + 1, type_, payload))
                .collect::<Vec<_>>()
        })
        .prop_flat_map(|sorted| {
            let shuffled = Just(sorted.clone()).prop_shuffle();
            (Just(sorted), shuffled)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn the_index_count_matches_the_materialized_transcript((sorted, mut shuffled) in log()) {
        let counts = fold_counts(&mut shuffled);
        let (messages, _) = fold_session_records(&sorted);
        prop_assert_eq!(counts.message_count, messages.len() as u64, "{:#?}", sorted);
        let tools = sorted
            .iter()
            .filter(|r| r.type_ == "tool_call" || r.type_ == "tool_call_update")
            .count() as u64;
        prop_assert_eq!(counts.tool_count, tools);
    }
}

/// #3379: a chunk whose content has no `type` and no text opens a message in
/// `fold_session_records` but not in `fold_step`, so the counts part. Un-ignore once the two
/// folds agree on this shape.
#[test]
#[ignore = "#3379: fold_step and fold_session_records disagree on untyped chunk content"]
fn an_untyped_empty_chunk_is_counted_alike() {
    let sorted = vec![record(
        1,
        "message_chunk",
        json!({ "role": "agent", "content": { "text": "" } }),
    )];
    let mut shuffled = sorted.clone();
    let counts = fold_counts(&mut shuffled);
    assert_eq!(
        counts.message_count,
        fold_session_records(&sorted).0.len() as u64
    );
}
