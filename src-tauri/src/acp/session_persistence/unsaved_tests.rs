//! A disk that is full for a while only delays the history of a chat.

use std::time::Duration;

use super::*;
use serde_json::json;

const CHAT: &str = "chat-unsaved";

async fn chat(label: &str) -> (PathBuf, Arc<SessionPersistence>) {
    let root = std::env::temp_dir().join(format!(
        "termul-unsaved-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: CHAT.to_string(),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    push(&persistence, 1, "user_prompt", prompt());
    persistence.flush_session(CHAT).await.unwrap();
    (root, persistence)
}

fn prompt() -> Value {
    json!({ "turnId": "turn", "content": [{ "type": "text", "text": "prompt" }] })
}

fn reply(text: &str) -> Value {
    json!({ "role": "agent", "content": { "type": "text", "text": text } })
}

fn tool() -> Value {
    json!({ "toolCall": { "toolCallId": "tool", "kind": "edit", "status": "completed" } })
}

fn push(persistence: &SessionPersistence, seq: u64, type_: &str, payload: Value) {
    persistence
        .enqueue_event(PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: CHAT.to_string(),
            seq,
            type_: type_.to_string(),
            recorded_at: 1_000 + seq,
            payload,
        })
        .unwrap();
}

/// Returns once the writer has tried all it was given: whether the disk took everything.
async fn drain(persistence: &SessionPersistence) -> bool {
    let runtime = persistence.runtime(CHAT).unwrap();
    persistence.flush_writer(&runtime, CHAT).await.is_ok()
}

/// Sends nothing to the writer, so it has to act on its own.
async fn until_healthy(persistence: &SessionPersistence) {
    for _ in 0..1_000 {
        if persistence.ensure_writer_healthy(CHAT).is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the writer did not heal");
}

fn saved(persistence: &SessionPersistence) -> Vec<u64> {
    let records = persistence.replay_after(CHAT, 0).unwrap();
    records.iter().map(|record| record.seq).collect()
}

/// Clients drop old messages from memory after a full read, so it may only succeed once the disk
/// has everything.
#[tokio::test]
async fn a_full_read_waits_for_what_a_full_disk_refused_and_then_has_it() {
    let (root, persistence) = chat("full-read").await;
    persistence.set_disk_full_for_test(true);
    push(&persistence, 2, "message_chunk", reply("while full"));
    push(&persistence, 3, "tool_call", tool());
    assert!(!drain(&persistence).await);
    assert!(persistence.session_payload_async(CHAT).await.is_err());
    let tail = persistence.session_payload_tail_async(CHAT, 10).await;
    assert_eq!(tail.unwrap().messages.len(), 1);

    persistence.set_disk_full_for_test(false);
    until_healthy(&persistence).await;
    let full = persistence.session_payload_async(CHAT).await.unwrap();
    assert_eq!(full.messages.len(), 2);
    assert_eq!(saved(&persistence), vec![1, 2, 3]);
    let _ = fs::remove_dir_all(root);
}

/// The message log takes writes here and the tool log does not, as when only a small record fits.
#[tokio::test]
async fn a_later_record_waits_behind_the_one_the_disk_refused() {
    let (root, persistence) = chat("order").await;
    let key = persistence.metadata(CHAT).unwrap().storage_key;
    let dir = persistence.session_dir(&key).unwrap();
    let (messages, tools) = (dir.join(MESSAGES_FILE), dir.join(TOOL_CALLS_FILE));
    fs::remove_file(&tools).unwrap();
    fs::create_dir(&tools).unwrap();
    push(&persistence, 2, "tool_call", tool());
    push(&persistence, 3, "message_chunk", reply("later"));
    assert!(!drain(&persistence).await);
    assert_eq!(fs::read_to_string(&messages).unwrap().lines().count(), 1);

    fs::remove_dir(&tools).unwrap();
    until_healthy(&persistence).await;
    assert_eq!(saved(&persistence), vec![1, 2, 3]);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_chat_heals_after_a_flush_on_a_full_disk() {
    let (root, persistence) = chat("flush").await;
    persistence.set_disk_full_for_test(true);
    assert!(persistence.flush_session(CHAT).await.is_err());
    assert!(persistence.ensure_writer_healthy(CHAT).is_err());
    persistence.set_disk_full_for_test(false);
    until_healthy(&persistence).await;
    persistence.flush_session(CHAT).await.unwrap();
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_chat_that_closes_saves_what_waited() {
    let (root, persistence) = chat("close").await;
    persistence.set_disk_full_for_test(true);
    push(&persistence, 2, "message_chunk", reply("while full"));
    assert!(!drain(&persistence).await);
    persistence.set_disk_full_for_test(false);
    persistence
        .finalize_session(CHAT, PersistedSessionStatus::Closed)
        .await
        .unwrap();
    assert_eq!(saved(&persistence), vec![1, 2]);
    assert!(matches!(
        persistence.ensure_writer_healthy(CHAT),
        Err(SessionPersistenceError::SessionNotFound)
    ));
    let _ = fs::remove_dir_all(root);
}

/// `agent-b` takes the chat over while the disk is full, and `agent-a` stops after that.
#[tokio::test]
async fn an_agent_that_takes_over_on_a_full_disk_keeps_what_waits() {
    let (root, persistence) = chat("takeover").await;
    persistence
        .reopen_writer_for(CHAT, Some("agent-a"))
        .await
        .unwrap();
    persistence.set_disk_full_for_test(true);
    push(&persistence, 2, "message_chunk", reply("while full"));
    assert!(!drain(&persistence).await);
    assert_eq!(
        persistence
            .reopen_writer_for(CHAT, Some("agent-b"))
            .await
            .unwrap(),
        WriterClaim::Claimed {
            previous: Some("agent-a".to_string())
        }
    );
    persistence
        .finalize_session_for(CHAT, PersistedSessionStatus::Closed, Some("agent-a"))
        .await
        .unwrap();

    persistence.set_disk_full_for_test(false);
    until_healthy(&persistence).await;
    assert_eq!(saved(&persistence), vec![1, 2]);
    let _ = fs::remove_dir_all(root);
}

/// Seq 1 is already in the log, so writing it again can never work.
#[tokio::test]
async fn a_record_the_log_cannot_take_holds_up_nothing_and_stays_a_failure() {
    let (root, persistence) = chat("stale").await;
    push(&persistence, 1, "message_chunk", reply("stale"));
    push(&persistence, 2, "message_chunk", reply("next"));
    assert!(drain(&persistence).await);
    assert_eq!(saved(&persistence), vec![1, 2]);
    assert!(persistence.ensure_writer_healthy(CHAT).is_err());
    let _ = fs::remove_dir_all(root);
}

/// Once a record does not fit, those after it are lost too, until the disk takes something.
#[tokio::test]
async fn a_chat_over_the_limit_loses_records_until_the_disk_takes_some() {
    let (root, persistence) = chat("limit").await;
    let key = persistence.metadata(CHAT).unwrap().storage_key;
    let tools = persistence.session_dir(&key).unwrap().join(TOOL_CALLS_FILE);
    let more_than_half = "x".repeat(40 * 1024);
    persistence.set_disk_full_for_test(true);
    push(&persistence, 2, "message_chunk", reply("first"));
    push(&persistence, 3, "message_chunk", reply(&more_than_half));
    push(&persistence, 4, "tool_call", tool());
    push(&persistence, 5, "message_chunk", reply(&more_than_half));
    push(&persistence, 6, "message_chunk", reply("small and lost"));
    assert!(!drain(&persistence).await);

    // The disk takes 2 and 3 now, and still refuses 4.
    fs::remove_file(&tools).unwrap();
    fs::create_dir(&tools).unwrap();
    persistence.set_disk_full_for_test(false);
    assert!(!drain(&persistence).await);
    push(&persistence, 7, "message_chunk", reply(&more_than_half));
    assert!(!drain(&persistence).await);

    fs::remove_dir(&tools).unwrap();
    until_healthy(&persistence).await;
    assert_eq!(saved(&persistence), vec![1, 2, 3, 4, 7]);
    let _ = fs::remove_dir_all(root);
}
