//! Who may finalize a session writer, and how long a writer that failed keeps
//! refusing host sends after it was finalized.

use super::*;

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
