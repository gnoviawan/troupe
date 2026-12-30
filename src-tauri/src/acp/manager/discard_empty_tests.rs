use std::sync::Arc;

use serde_json::json;

use super::EmptyChatDiscard;
use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};
use crate::acp::{AcpManager, SessionPersistence, SessionPersistenceError, SessionRegistration};

async fn registered(label: &str) -> (std::path::PathBuf, Arc<SessionPersistence>) {
    let root = std::env::temp_dir().join(format!("termul-discard-empty-{label}-{}", uuid::Uuid::new_v4()));
    let cwd = root.join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("sessions")).await.unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: "s-1".to_string(),
            stable_agent_namespace: Some("config:claude".to_string()),
            runtime_agent_id: Some("agent-1".to_string()),
            project_id: Some("p-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    (root, persistence)
}

/// Another client's first prompt, accepted by the host and queued, not yet flushed.
fn queue_user_prompt(persistence: &SessionPersistence) {
    persistence
        .enqueue_event(PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: "s-1".to_string(),
            seq: 1,
            type_: "user_prompt".to_string(),
            recorded_at: 1_001,
            payload: json!({
                "agentId": "agent-1",
                "sessionId": "s-1",
                "turnId": "turn-1",
                "content": [{ "type": "text", "text": "keep me" }],
            }),
        })
        .unwrap();
}

fn listed(persistence: &SessionPersistence) -> bool {
    persistence.list_sessions().iter().any(|entry| entry.session_id == "s-1")
}

#[tokio::test]
async fn an_empty_chat_is_deleted() {
    let (root, persistence) = registered("empty").await;
    let acp = AcpManager::new(vec![]);
    let outcome = acp.delete_persisted_session_if_empty(&persistence, "s-1").await.unwrap();
    assert_eq!(outcome, EmptyChatDiscard::Deleted);
    assert!(!listed(&persistence), "the empty chat left the index");
    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// #2529: a prompt another client sent while the replacement started is still queued for
/// the writer; the discard drains it first, sees the message and keeps the chat.
#[tokio::test]
async fn a_chat_another_client_just_used_is_kept() {
    let (root, persistence) = registered("used").await;
    queue_user_prompt(&persistence);
    let acp = AcpManager::new(vec![]);
    let outcome = acp.delete_persisted_session_if_empty(&persistence, "s-1").await.unwrap();
    assert_eq!(outcome, EmptyChatDiscard::Kept);
    assert!(listed(&persistence), "the used chat stays");
    assert!(persistence.metadata("s-1").unwrap().message_count > 0);
    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn an_absent_chat_is_not_found() {
    let (root, persistence) = registered("absent").await;
    let acp = AcpManager::new(vec![]);
    let outcome = acp.delete_persisted_session_if_empty(&persistence, "nope").await;
    assert!(matches!(outcome, Err(SessionPersistenceError::SessionNotFound)), "{outcome:?}");
    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// The host crashed after the message was in the log and before its count was saved.
#[tokio::test]
async fn a_chat_whose_messages_were_not_counted_before_a_crash_is_kept() {
    let (root, persistence) = registered("uncounted").await;
    let folder = root.join("sessions").join(persistence.metadata("s-1").unwrap().storage_key);
    let saved = std::fs::read(folder.join("metadata.json")).unwrap();
    queue_user_prompt(&persistence);
    persistence.flush_session("s-1").await.unwrap();
    persistence.shutdown().await.unwrap();
    std::fs::write(folder.join("metadata.json"), saved).unwrap();

    let restarted = SessionPersistence::open(root.join("sessions")).await.unwrap();
    assert_eq!(restarted.metadata("s-1").unwrap().message_count, 0, "the count is of before the message");
    let acp = AcpManager::new(vec![]);
    let outcome = acp.delete_persisted_session_if_empty(&restarted, "s-1").await.unwrap();
    assert_eq!(outcome, EmptyChatDiscard::Kept);
    assert!(folder.join("messages.jsonl").is_file());
    let _ = std::fs::remove_dir_all(root);
}
