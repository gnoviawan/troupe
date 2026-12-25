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
async fn a_turn_replaces_a_failed_writer_once_the_disk_takes_writes() {
    let root = temp_dir("before-turn");
    let persistence = registered(&root).await;
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");

    let index = break_index(&root);
    persistence
        .heal_writer_before_turn("session-1", "agent-a")
        .await;
    assert!(is_unhealthy(persistence.ensure_writer_healthy("session-1")));
    assert!(persistence.inner.sessions.lock().contains_key("session-1"));

    fs::remove_dir_all(&index).unwrap();
    persistence
        .heal_writer_before_turn("session-1", "agent-a")
        .await;
    persistence.ensure_writer_healthy("session-1").unwrap();
    assert!(persistence.held_by_another("session-1", "agent-b"));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_turn_of_a_copy_leaves_the_writer_to_the_agent_that_holds_the_chat() {
    let root = temp_dir("copy-turn");
    let persistence = registered(&root).await;
    persistence
        .reopen_writer_for("session-1", Some("agent-b"))
        .await
        .unwrap();
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");
    persistence
        .heal_writer_before_turn("session-1", "agent-a")
        .await;
    assert!(is_unhealthy(persistence.ensure_writer_healthy("session-1")));
    assert!(persistence.held_by_another("session-1", "agent-a"));
    let _ = fs::remove_dir_all(root);
}

/// A turn of `agent-a` that waits for the registration lock to heal the writer.
async fn heal_behind_the_lock(
    persistence: &Arc<SessionPersistence>,
) -> tokio::task::JoinHandle<()> {
    let persistence = Arc::clone(persistence);
    let heal = tokio::spawn(async move {
        persistence
            .heal_writer_before_turn("session-1", "agent-a")
            .await;
    });
    tokio::task::yield_now().await;
    heal
}

#[tokio::test]
async fn a_chat_that_closes_before_the_heal_stays_closed() {
    let root = temp_dir("heal-closed");
    let persistence = registered(&root).await;
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");
    let guard = persistence.inner.registration_lock.lock().await;
    let heal = heal_behind_the_lock(&persistence).await;
    let runtime = persistence.runtime("session-1").unwrap();
    let _ = persistence
        .finalize_locked("session-1", &runtime, PersistedSessionStatus::Closed)
        .await;
    drop(guard);
    heal.await.unwrap();
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));
    persistence
        .heal_writer_before_turn("session-1", "agent-a")
        .await;
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));
    let _ = fs::remove_dir_all(root);
}

/// The agent holds the chat although its writer could not be reopened.
#[tokio::test]
async fn a_turn_installs_the_writer_that_a_reopen_on_a_full_disk_could_not() {
    let root = temp_dir("heal-reopen");
    let persistence = registered(&root).await;
    persistence
        .finalize_session("session-1", PersistedSessionStatus::Closed)
        .await
        .unwrap();
    let index = break_index(&root);
    persistence
        .reopen_writer_for("session-1", Some("agent-a"))
        .await
        .unwrap_err();
    assert!(!persistence.inner.sessions.lock().contains_key("session-1"));

    fs::remove_dir_all(&index).unwrap();
    persistence
        .heal_writer_before_turn("session-1", "agent-a")
        .await;
    persistence.ensure_writer_healthy("session-1").unwrap();
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn an_agent_that_reopens_the_chat_before_the_heal_keeps_the_writer() {
    let root = temp_dir("heal-reopened");
    let persistence = registered(&root).await;
    persistence.mark_writer_unhealthy_for_test("session-1", "disk full");
    let guard = persistence.inner.registration_lock.lock().await;
    let heal = heal_behind_the_lock(&persistence).await;
    persistence
        .reopen_writer_locked("session-1", Some("agent-b"))
        .await
        .unwrap();
    drop(guard);
    heal.await.unwrap();
    assert!(persistence.held_by_another("session-1", "agent-a"));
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
