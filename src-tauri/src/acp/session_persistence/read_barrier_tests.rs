//! A chat still opens after its writer failed, or while the disk is full: what
//! is already on disk is valid history, and only the newest records may lag.
//! Only the full read still refuses.

use super::*;
use serde_json::json;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-read-barrier-{label}-{}-{}",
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

async fn small_chat(label: &str) -> (PathBuf, Arc<SessionPersistence>, String) {
    let root = temp_dir(label);
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    let session_id = format!("barrier-{label}");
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
    for turn in 0..4u64 {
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

/// Clients drop old messages from memory after a full read succeeds.
#[tokio::test]
async fn the_full_read_refuses_while_the_history_may_be_unsaved() {
    let (root, persistence, session_id) = small_chat("full").await;
    persistence.mark_writer_unhealthy_for_test(&session_id, "disk full");
    assert!(matches!(
        persistence.session_payload_async(&session_id).await,
        Err(SessionPersistenceError::PersistenceUnhealthy(_))
    ));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_chat_opens_while_its_writer_is_broken() {
    let (root, persistence, session_id) = small_chat("tail").await;
    persistence.mark_writer_unhealthy_for_test(&session_id, "disk full");
    let tail = persistence
        .session_payload_tail_async(&session_id, 2)
        .await
        .unwrap();
    assert_eq!(tail.messages.len(), 2);
    let _ = fs::remove_dir_all(root);
}

/// A tool log out of seq order takes the older tail read, and that one reads the whole log when its
/// window holds too few messages.
#[tokio::test]
async fn a_chat_with_an_unordered_tool_log_opens_while_its_writer_is_broken() {
    let (root, persistence, session_id) = small_chat("unordered").await;
    let push = |seq, type_: &str, payload| {
        let event = record(&session_id, seq, type_, payload);
        persistence.enqueue_event(event).unwrap();
    };
    for seq in [13, 14] {
        let id = format!("tool-{seq}");
        let call = json!({ "toolCallId": id, "kind": "edit", "status": "completed" });
        push(seq, "tool_call", json!({ "toolCall": call }));
    }
    let content = json!({ "type": "text", "text": "long" });
    push(
        15,
        "user_prompt",
        json!({ "turnId": "long", "content": [content] }),
    );
    for seq in 16..26 {
        push(
            seq,
            "message_chunk",
            json!({ "role": "agent", "content": content }),
        );
    }
    push(
        26,
        "prompt_complete",
        json!({ "turnId": "long", "stopReason": "end_turn" }),
    );
    persistence.flush_session(&session_id).await.unwrap();
    let key = persistence.metadata(&session_id).unwrap().storage_key;
    let tools = persistence.session_dir(&key).unwrap().join(TOOL_CALLS_FILE);
    let log = fs::read_to_string(&tools).unwrap();
    let unordered: Vec<&str> = log.lines().rev().collect();
    fs::write(&tools, unordered.join("\n") + "\n").unwrap();
    persistence.mark_writer_unhealthy_for_test(&session_id, "disk full");

    let tail = persistence
        .session_payload_tail_async(&session_id, 3)
        .await
        .unwrap();
    assert_eq!(tail.messages.len(), 3);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn older_messages_load_while_the_writer_is_broken() {
    let (root, persistence, session_id) = small_chat("before").await;
    let full = persistence
        .session_payload_async(&session_id)
        .await
        .unwrap();
    let anchor = full.messages[full.messages.len() - 2].seq;
    let healthy = persistence
        .session_payload_before_async(&session_id, anchor, 3)
        .await
        .unwrap();
    assert!(!healthy.messages.is_empty());
    persistence.mark_writer_unhealthy_for_test(&session_id, "disk full");
    let page = persistence
        .session_payload_before_async(&session_id, anchor, 3)
        .await
        .unwrap();
    assert_eq!(page.messages.len(), healthy.messages.len());
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_closed_chat_opens_while_the_index_cannot_be_written() {
    let (root, persistence, session_id) = small_chat("closed").await;
    persistence
        .finalize_session(&session_id, PersistedSessionStatus::Closed)
        .await
        .unwrap();
    let index = persistence.index_path_for_test();
    fs::remove_file(&index).unwrap();
    fs::create_dir_all(index.join("blocker")).unwrap();
    assert!(persistence.flush_session(&session_id).await.is_err());
    let tail = persistence
        .session_payload_tail_async(&session_id, 2)
        .await
        .unwrap();
    assert_eq!(tail.messages.len(), 2);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn reads_still_fail_for_an_unknown_session() {
    let root = temp_dir("unknown");
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    assert!(matches!(
        persistence.session_payload_async("never-registered").await,
        Err(SessionPersistenceError::SessionNotFound)
    ));
    assert!(matches!(
        persistence
            .session_payload_tail_async("never-registered", 10)
            .await,
        Err(SessionPersistenceError::SessionNotFound)
    ));
    assert!(matches!(
        persistence
            .session_payload_before_async("never-registered", 10, 10)
            .await,
        Err(SessionPersistenceError::SessionNotFound)
    ));
    let _ = fs::remove_dir_all(root);
}
