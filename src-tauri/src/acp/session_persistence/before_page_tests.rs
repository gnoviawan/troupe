//! Cursor pages match a slice of the full transcript and parse only the window.

use super::tail_scan::FULL_PARSES;
use super::*;
use crate::acp::session_payload::MaterializedSessionPayload;
use serde_json::json;
use std::io::Write;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-before-page-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn record(session_id: &str, seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_000 + seq,
        payload,
    }
}

async fn long_chat(label: &str, turns: u64) -> (PathBuf, Arc<SessionPersistence>, String) {
    let root = temp_dir(label);
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    let session_id = format!("before-{label}");
    persistence
        .register_session(SessionRegistration {
            session_id: session_id.clone(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    for turn in 0..turns {
        let base = turn * 3;
        persistence
            .enqueue_event(record(
                &session_id,
                base + 1,
                "user_prompt",
                json!({
                    "turnId": format!("turn-{turn}"),
                    "content": [{ "type": "text", "text": format!("prompt {turn}") }],
                }),
            ))
            .unwrap();
        persistence
            .enqueue_event(record(
                &session_id,
                base + 2,
                "message_chunk",
                json!({
                    "role": "agent",
                    "content": { "type": "text", "text": format!("reply {turn}") },
                }),
            ))
            .unwrap();
        persistence
            .enqueue_event(record(
                &session_id,
                base + 3,
                "prompt_complete",
                json!({ "turnId": format!("turn-{turn}"), "stopReason": "end_turn" }),
            ))
            .unwrap();
    }
    persistence.flush_session(&session_id).await.unwrap();
    (root, persistence, session_id)
}

#[tokio::test]
async fn before_page_matches_the_full_transcript_slice_and_stops_early() {
    let (root, persistence, session_id) = long_chat("slice", 24).await;
    let full = persistence
        .session_payload_async(&session_id)
        .await
        .unwrap();
    assert!(full.messages.len() > 20, "folded {}", full.messages.len());
    let anchor_at = full.messages.len() - 8;
    let before_seq = full.messages[anchor_at].seq;
    FULL_PARSES.lock().remove(&session_id);
    let page = persistence
        .session_payload_before_async(&session_id, before_seq, 5)
        .await
        .unwrap();
    // Five older messages, moved back to the user row that opens their turn.
    let start = (0..=anchor_at - 5)
        .rev()
        .find(|&i| full.messages[i].role == "user")
        .unwrap();
    assert!(start < anchor_at - 5, "the cut fell inside a turn");
    let expect = &full.messages[start..=anchor_at];
    assert_eq!(page.messages[0].role, "user");
    assert_eq!(page.messages.len(), expect.len());
    for (got, want) in page.messages.iter().zip(expect.iter()) {
        assert_eq!(got.id, want.id);
        assert_eq!(got.seq, want.seq);
        assert_eq!(got.blocks, want.blocks);
    }
    assert_eq!(page.exhausted, Some(false), "a page in the middle is not the start");
    let wire = serde_json::to_value(&page).unwrap();
    assert_eq!(
        wire.get("exhausted"),
        Some(&serde_json::json!(false)),
        "a non-exhausted page keeps the flag on the wire"
    );
    let full_wire = serde_json::to_value(&full).unwrap();
    assert!(
        full_wire.get("exhausted").is_none(),
        "a full payload omits the page flag"
    );
    let parsed = FULL_PARSES.lock().get(&session_id).copied().unwrap_or(0);
    // 24 turns are 72 records. The page is one turn more than five older messages plus the anchor.
    assert!(
        parsed < 40,
        "parsed {parsed} records for one page of a {}-record chat",
        24 * 3
    );
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn before_page_at_the_first_message_is_exhausted() {
    let (root, persistence, session_id) = long_chat("head", 6).await;
    let full = persistence
        .session_payload_async(&session_id)
        .await
        .unwrap();
    let page = persistence
        .session_payload_before_async(&session_id, full.messages[0].seq, 5)
        .await
        .unwrap();
    assert_eq!(page.messages.len(), 1);
    assert_eq!(page.messages[0].id, full.messages[0].id);
    assert_eq!(page.exhausted, Some(true));
    let wire = serde_json::to_value(&page).unwrap();
    assert_eq!(wire.get("exhausted"), Some(&serde_json::json!(true)));
    let _ = fs::remove_dir_all(root);
}

/// Tail and page split one chat's calls at the tail's first message: each call
/// comes once as a card, with the messages around it.
#[tokio::test]
async fn a_tail_and_the_page_before_it_carry_each_tool_call_once() {
    let (root, persistence, session_id) = long_chat("calls", 0).await;
    let turns = 12u64;
    for turn in 0..turns {
        let base = turn * 4;
        for (at, type_, payload) in [
            (1, "user_prompt", json!({ "turnId": format!("turn-{turn}"),
                "content": [{ "type": "text", "text": format!("prompt {turn}") }] })),
            (2, "tool_call", json!({ "toolCall": { "toolCallId": format!("call-{turn}"),
                "kind": "execute", "status": "completed", "title": format!("run {turn}") } })),
            (3, "message_chunk", json!({ "role": "agent",
                "content": { "type": "text", "text": format!("reply {turn}") } })),
            (4, "prompt_complete", json!({ "turnId": format!("turn-{turn}"),
                "stopReason": "end_turn" })),
        ] {
            persistence
                .enqueue_event(record(&session_id, base + at, type_, payload))
                .unwrap();
        }
    }
    persistence.flush_session(&session_id).await.unwrap();
    // Odd, so the tail starts at a reply: its turn's call is before the window.
    let tail = persistence
        .session_payload_tail_async(&session_id, 5)
        .await
        .unwrap();
    let page = persistence
        .session_payload_before_async(&session_id, tail.messages[0].seq, 50)
        .await
        .unwrap();
    let cards = |payload: &MaterializedSessionPayload| -> Vec<String> {
        payload
            .tool_calls
            .iter()
            .filter(|call| !call.restored_summary)
            .map(|call| call.title.clone().unwrap())
            .collect()
    };
    assert_eq!(cards(&tail), ["run 10", "run 11"]);
    let older: Vec<String> = (0..10).map(|turn| format!("run {turn}")).collect();
    assert_eq!(cards(&page), older);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn before_page_unknown_session_is_not_found() {
    let root = temp_dir("missing");
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    let error = persistence
        .session_payload_before_async("missing", 10, 5)
        .await
        .unwrap_err();
    assert!(matches!(error, SessionPersistenceError::SessionNotFound));
    let _ = fs::remove_dir_all(root);
}

/// A tool record that reuses a message's seq is corrupt, as the full read says.
/// The page read reaches the same verdict instead of folding both records.
#[tokio::test]
async fn before_page_rejects_a_seq_shared_by_both_logs_like_the_full_read() {
    let (root, persistence, session_id) = long_chat("shared-seq", 4).await;
    persistence.shutdown().await.unwrap();
    let metadata = persistence.metadata(&session_id).unwrap();
    let tool_calls = persistence
        .inner
        .root
        .join(&metadata.storage_key)
        .join(TOOL_CALLS_FILE);
    let mut line = serde_json::to_vec(&record(
        &session_id,
        5,
        "tool_call",
        json!({ "sessionId": session_id, "toolCallId": "call-1", "title": "Read" }),
    ))
    .unwrap();
    line.push(b'\n');
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tool_calls)
        .unwrap()
        .write_all(&line)
        .unwrap();
    drop(persistence);

    let reopened = SessionPersistence::open(root.join("store")).await.unwrap();
    let full = reopened.session_payload_async(&session_id).await;
    let page = reopened
        .session_payload_before_async(&session_id, 12, 50)
        .await;
    assert!(matches!(full, Err(SessionPersistenceError::CorruptSession)));
    assert!(matches!(page, Err(SessionPersistenceError::CorruptSession)));
    let _ = fs::remove_dir_all(root);
}
