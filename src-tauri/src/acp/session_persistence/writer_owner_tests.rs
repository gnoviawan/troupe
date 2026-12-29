//! Who may finalize a session writer, and how long a writer that failed keeps
//! refusing host sends after it was finalized.

use super::*;
use serde_json::json;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-writer-owner-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

async fn registered(root: &Path) -> Arc<SessionPersistence> {
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: "session-1".to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    persistence
}

fn is_unhealthy(result: Result<()>) -> bool {
    matches!(
        result,
        Err(SessionPersistenceError::PersistenceUnhealthy(_))
    )
}

/// Make the index write (the reopen durability probe) fail, as a full disk
/// does: a non-empty directory sits where the index file goes.
fn break_index(root: &Path) -> PathBuf {
    let index = root.join("store").join(INDEX_FILE);
    let _ = fs::remove_file(&index);
    fs::create_dir_all(index.join("blocker")).unwrap();
    index
}

#[tokio::test]
async fn a_writer_finalized_unhealthy_refuses_until_a_reopen_passes_the_probe() {
    let root = temp_dir("probe");
    let persistence = registered(&root).await;
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");
    let _ = persistence
        .finalize_session("session-1", PersistedSessionStatus::Error)
        .await;
    assert!(is_unhealthy(persistence.ensure_writer_healthy("session-1")));

    // The disk still cannot persist: the reopened writer stays refused.
    let index = break_index(&root);
    assert!(persistence.reopen_writer("session-1").await.is_err());
    assert!(is_unhealthy(persistence.ensure_writer_healthy("session-1")));
    let _ = persistence
        .finalize_session("session-1", PersistedSessionStatus::Error)
        .await;
    assert!(is_unhealthy(persistence.ensure_writer_healthy("session-1")));

    // Space is back: a reopen that persists accepts host sends again.
    fs::remove_dir_all(&index).unwrap();
    persistence.reopen_writer("session-1").await.unwrap();
    persistence.ensure_writer_healthy("session-1").unwrap();
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_healthy_writer_finalized_is_not_remembered_as_failed() {
    let root = temp_dir("healthy");
    let persistence = registered(&root).await;
    persistence
        .finalize_session("session-1", PersistedSessionStatus::Closed)
        .await
        .unwrap();
    assert!(matches!(
        persistence.ensure_writer_healthy("session-1"),
        Err(SessionPersistenceError::SessionNotFound)
    ));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn deleting_a_session_forgets_its_failed_writer() {
    let root = temp_dir("delete");
    let persistence = registered(&root).await;
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");
    let _ = persistence
        .finalize_session("session-1", PersistedSessionStatus::Error)
        .await;
    persistence.delete_session("session-1").await.unwrap();
    assert!(persistence
        .inner
        .finalized_unhealthy
        .lock()
        .get("session-1")
        .is_none());
    assert!(matches!(
        persistence.ensure_writer_healthy("session-1"),
        Err(SessionPersistenceError::SessionNotFound)
    ));
    let _ = fs::remove_dir_all(root);
}

/// The detach-before-finalize window: agent A stopped but its teardown has
/// not finalized yet when agent B resumes the chat. B claims the writer, so
/// A's late finalize leaves it in place and B's turn still persists.
#[tokio::test]
async fn a_late_teardown_leaves_a_writer_another_agent_reopened() {
    let root = temp_dir("handoff");
    let persistence = registered(&root).await;
    persistence
        .reopen_writer_for("session-1", Some("agent-b"))
        .await
        .unwrap();
    persistence
        .finalize_session_for("session-1", PersistedSessionStatus::Closed, Some("agent-a"))
        .await
        .unwrap();
    assert!(persistence.inner.sessions.lock().contains_key("session-1"));
    persistence.ensure_writer_healthy("session-1").unwrap();
    assert_eq!(
        persistence.metadata("session-1").unwrap().status,
        PersistedSessionStatus::Active
    );

    persistence
        .finalize_session_for("session-1", PersistedSessionStatus::Closed, Some("agent-b"))
        .await
        .unwrap();
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn an_unclaimed_writer_is_finalized_by_any_teardown() {
    let root = temp_dir("unclaimed");
    let persistence = registered(&root).await;
    persistence
        .finalize_session_for("session-1", PersistedSessionStatus::Closed, Some("agent-a"))
        .await
        .unwrap();
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));
    // A reopen after the teardown installs a writer the new agent owns.
    persistence
        .reopen_writer_for("session-1", Some("agent-b"))
        .await
        .unwrap();
    persistence
        .finalize_session_for("session-1", PersistedSessionStatus::Closed, Some("agent-a"))
        .await
        .unwrap();
    persistence.ensure_writer_healthy("session-1").unwrap();
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn claiming_a_failed_installed_writer_replaces_it_behind_the_probe() {
    let root = temp_dir("claim-unhealthy");
    let persistence = registered(&root).await;
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");

    // The disk still cannot persist: the claim fails and leaves nothing
    // installed, and the failure keeps refusing.
    let index = break_index(&root);
    assert!(persistence
        .reopen_writer_for("session-1", Some("agent-b"))
        .await
        .is_err());
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));
    assert!(is_unhealthy(persistence.ensure_writer_healthy("session-1")));

    // Space is back: a fresh writer passes the probe and is healthy.
    fs::remove_dir_all(&index).unwrap();
    assert_eq!(
        persistence
            .reopen_writer_for("session-1", Some("agent-b"))
            .await
            .unwrap(),
        WriterClaim::Installed
    );
    persistence.ensure_writer_healthy("session-1").unwrap();
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn claiming_a_failed_live_writer_heals_it_when_the_disk_persists() {
    let root = temp_dir("claim-live-unhealthy");
    let persistence = registered(&root).await;
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");
    assert!(is_unhealthy(persistence.ensure_writer_healthy("session-1")));
    assert_eq!(
        persistence
            .reopen_writer_for("session-1", Some("agent-b"))
            .await
            .unwrap(),
        WriterClaim::Installed
    );
    persistence.ensure_writer_healthy("session-1").unwrap();
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_failed_reopen_closes_the_writer_it_installed() {
    let root = temp_dir("release-installed");
    let persistence = registered(&root).await;
    persistence
        .finalize_session("session-1", PersistedSessionStatus::Closed)
        .await
        .unwrap();
    let claim = persistence
        .reopen_writer_for("session-1", Some("agent-b"))
        .await
        .unwrap();
    assert_eq!(claim, WriterClaim::Installed);
    persistence
        .release_claim("session-1", Some("agent-b"), claim)
        .await;
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));
    assert_eq!(
        persistence.metadata("session-1").unwrap().status,
        PersistedSessionStatus::Closed
    );
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_failed_reopen_gives_a_claimed_writer_back_to_its_holder() {
    let root = temp_dir("release-claimed");
    let persistence = registered(&root).await;
    persistence
        .reopen_writer_for("session-1", Some("agent-a"))
        .await
        .unwrap();
    let claim = persistence
        .reopen_writer_for("session-1", Some("agent-b"))
        .await
        .unwrap();
    assert_eq!(
        claim,
        WriterClaim::Claimed {
            previous: Some("agent-a".to_string())
        }
    );
    persistence
        .release_claim("session-1", Some("agent-b"), claim)
        .await;
    // Agent A still holds it, so its own teardown finalizes it.
    assert!(persistence.inner.sessions.lock().contains_key("session-1"));
    persistence
        .finalize_session_for("session-1", PersistedSessionStatus::Closed, Some("agent-a"))
        .await
        .unwrap();
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_failed_reopen_closes_a_claimed_writer_whose_holder_already_stopped() {
    let root = temp_dir("release-orphan");
    let persistence = registered(&root).await;
    persistence
        .reopen_writer_for("session-1", Some("agent-a"))
        .await
        .unwrap();
    let claim = persistence
        .reopen_writer_for("session-1", Some("agent-b"))
        .await
        .unwrap();
    // Agent A's teardown passes the writer by while B holds the claim.
    persistence
        .finalize_session_for("session-1", PersistedSessionStatus::Closed, Some("agent-a"))
        .await
        .unwrap();
    assert!(persistence.inner.sessions.lock().contains_key("session-1"));
    persistence
        .release_claim("session-1", Some("agent-b"), claim)
        .await;
    assert!(
        !persistence.inner.sessions.lock().contains_key("session-1"),
        "no writer stays installed with no agent holding it"
    );
    assert_eq!(
        persistence.metadata("session-1").unwrap().status,
        PersistedSessionStatus::Closed
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_full_disk_is_told_apart_from_other_write_failures() {
    use crate::telemetry::catalog::WriterFailure;
    let failure = |error| super::writer::writer_failure(&error);
    #[cfg(not(windows))]
    let disk_full_code = 28;
    #[cfg(windows)]
    let disk_full_code = 112;

    assert_eq!(
        failure(SessionPersistenceError::Io(io::Error::from(
            io::ErrorKind::StorageFull
        ))),
        WriterFailure::DiskFull
    );
    assert_eq!(
        failure(SessionPersistenceError::Io(io::Error::from_raw_os_error(
            disk_full_code
        ))),
        WriterFailure::DiskFull
    );
    assert_eq!(
        failure(SessionPersistenceError::Io(io::Error::from(
            io::ErrorKind::PermissionDenied
        ))),
        WriterFailure::Io
    );
    assert_eq!(
        failure(SessionPersistenceError::CorruptSession),
        WriterFailure::Other
    );
}

/// A reopen copies the session's metadata, and an event without a writer marks the session before
/// the copy takes its place.
#[tokio::test]
async fn a_mark_set_during_a_reopen_is_kept() {
    let root = temp_dir("mark");
    let persistence = registered(&root).await;
    persistence.finalize_session("session-1", PersistedSessionStatus::Closed).await.unwrap();
    let copy = persistence.metadata("session-1").unwrap();
    persistence.note_head_ahead_of_durable("session-1");
    persistence.install_runtime(copy).unwrap();
    assert!(persistence.metadata("session-1").unwrap().head_ahead_of_durable);
    persistence.shutdown().await.unwrap();
    let _ = fs::remove_dir_all(root);
}

/// The index is a cache: a chat that was deleted is gone when it can't be saved, and the caller
/// has to hear so, as it tells others.
#[tokio::test]
async fn a_chat_is_deleted_also_when_the_index_cannot_be_saved() {
    let root = temp_dir("delete-index");
    let persistence = registered(&root).await;
    let folder = root.join("store").join(persistence.metadata("session-1").unwrap().storage_key);
    break_index(&root);
    persistence.delete_session("session-1").await.unwrap();
    assert!(persistence.list_sessions().is_empty() && !folder.exists());
    let _ = fs::remove_dir_all(root);
}

fn says(persistence: &SessionPersistence, seq: u64, type_: &str, mut payload: Value) {
    payload["sessionId"] = json!("session-1");
    let record = PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "session-1".to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: now_millis(),
        payload,
    };
    persistence.enqueue_event(record).unwrap();
}

/// Closes the host in order, and answers what the end of the open turn says.
async fn at_close(persistence: &SessionPersistence) -> Value {
    persistence.shutdown().await.unwrap();
    let records = persistence.replay_after("session-1", 0).unwrap();
    let end = records.last().unwrap();
    assert_eq!(end.payload["stopReason"], "interrupted");
    end.payload["atClose"].clone()
}

async fn until(what: &str, is_so: impl Fn() -> bool) {
    for _ in 0..1000 {
        if is_so() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("never came: {what}");
}

/// What a job does next goes by that: a step whose record is lost may have sent
/// something. The writer calls itself healthy again once a mark that could not
/// be saved is.
#[tokio::test]
async fn a_turn_that_lost_a_record_is_not_whole_at_the_close() {
    for (is_healed, is_next_turn) in [(false, false), (true, false), (true, true)] {
        let root = temp_dir(&format!("lost-{is_healed}-{is_next_turn}"));
        let persistence = registered(&root).await;
        let is_healthy = || persistence.ensure_writer_healthy("session-1").is_ok();
        says(
            &persistence,
            1,
            "user_prompt",
            json!({ "turnId": "turn-1", "content": [] }),
        );
        persistence.flush_session("session-1").await.unwrap();

        // No file can be written where a folder is.
        let folder = root
            .join("store")
            .join(persistence.metadata("session-1").unwrap().storage_key);
        let (tools, metadata) = (folder.join(TOOL_CALLS_FILE), folder.join(METADATA_FILE));
        let _ = fs::remove_file(&tools);
        fs::create_dir_all(tools.join("blocker")).unwrap();
        says(
            &persistence,
            2,
            "tool_call",
            json!({ "toolCall": { "toolCallId": "mail" } }),
        );
        until("the failure", || !is_healthy()).await;
        if is_healed {
            fs::remove_file(&metadata).unwrap();
            fs::create_dir_all(metadata.join("blocker")).unwrap();
            persistence.note_head_ahead_of_durable("session-1");
            says(&persistence, 3, "usage_update", json!({}));
            let is_written = || persistence.metadata("session-1").unwrap().last_seq == 3;
            until("a record after the mark", is_written).await;
            fs::remove_dir_all(&metadata).unwrap();
        }
        fs::remove_dir_all(&tools).unwrap();
        if is_healed {
            let end = json!({ "turnId": "turn-1", "stopReason": "end_turn" });
            let (type_, payload) = if is_next_turn {
                ("prompt_complete", end)
            } else {
                ("usage_update", json!({}))
            };
            says(&persistence, 4, type_, payload);
            until("a healthy writer", is_healthy).await;
        }
        if is_next_turn {
            says(
                &persistence,
                5,
                "user_prompt",
                json!({ "turnId": "turn-2", "content": [] }),
            );
        }
        assert_eq!(
            at_close(&persistence).await,
            is_next_turn,
            "healed: {is_healed}, next turn: {is_next_turn}"
        );
        let _ = fs::remove_dir_all(root);
    }
}

/// The writer before may have lost some of it.
#[tokio::test]
async fn a_turn_that_another_writer_began_is_not_whole_at_the_close() {
    let root = temp_dir("two-writers");
    let persistence = registered(&root).await;
    says(
        &persistence,
        1,
        "user_prompt",
        json!({ "turnId": "turn-1", "content": [] }),
    );
    persistence
        .finalize_session("session-1", PersistedSessionStatus::Error)
        .await
        .unwrap();
    persistence.reopen_writer("session-1").await.unwrap();
    assert_eq!(at_close(&persistence).await, false);
    let _ = fs::remove_dir_all(root);
}
