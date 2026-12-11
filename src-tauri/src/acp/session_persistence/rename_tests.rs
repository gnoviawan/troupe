//! A user rename (`LocalAlias`) of a project chat: stored as typed, kept
//! against a later agent or generated title, and kept across a restart.

use super::*;
use serde_json::json;

/// A store with one registered project chat, `session-1`. The returned
/// directory removes itself when dropped, also when an assertion fails.
async fn project_chat() -> (tempfile::TempDir, Arc<SessionPersistence>) {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.path().join("store"))
        .await
        .unwrap();
    let metadata = persistence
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
    assert_eq!(metadata.kind, SessionKind::Project);
    (root, persistence)
}

fn title_record(seq: u64, type_: &str, title: &str) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "session-1".to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: now_millis(),
        payload: json!({ "sessionId": "session-1", "title": title }),
    }
}

#[tokio::test]
async fn a_project_chat_takes_a_local_alias() {
    let (_root, persistence) = project_chat().await;
    let renamed = persistence
        .set_local_alias("session-1", "  Fix the login bug  ")
        .await
        .unwrap();
    assert_eq!(renamed.title.as_deref(), Some("Fix the login bug"));
    assert_eq!(renamed.title_source, Some(TitleSource::LocalAlias));
    let listed = persistence.list_sessions();
    assert_eq!(listed[0].title.as_deref(), Some("Fix the login bug"));
    persistence.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_alias_is_stored_as_typed() {
    let (_root, persistence) = project_chat().await;
    for typed in ["Title: Q4", "What should we do?", "\"Quoted\""] {
        let renamed = persistence
            .set_local_alias("session-1", typed)
            .await
            .unwrap();
        assert_eq!(renamed.title.as_deref(), Some(typed));
    }
    let long = "x".repeat(MAX_ALIAS_CHARS + 30);
    let renamed = persistence
        .set_local_alias("session-1", &long)
        .await
        .unwrap();
    assert_eq!(
        renamed.title.map(|t| t.chars().count()),
        Some(MAX_ALIAS_CHARS)
    );
    persistence.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_later_agent_title_does_not_replace_the_alias() {
    let (_root, persistence) = project_chat().await;
    persistence
        .enqueue_event(title_record(1, "session_info_update", "Agent pick"))
        .unwrap();
    persistence.flush_session("session-1").await.unwrap();
    assert_eq!(
        persistence.metadata("session-1").unwrap().title.as_deref(),
        Some("Agent pick")
    );

    persistence
        .set_local_alias("session-1", "My name")
        .await
        .unwrap();
    persistence
        .enqueue_event(title_record(2, "session_info_update", "Another agent pick"))
        .unwrap();
    persistence.flush_session("session-1").await.unwrap();
    let metadata = persistence.metadata("session-1").unwrap();
    assert_eq!(metadata.title.as_deref(), Some("My name"));
    assert_eq!(metadata.title_source, Some(TitleSource::LocalAlias));
    persistence.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_queued_generated_title_does_not_replace_the_alias() {
    let (_root, persistence) = project_chat().await;
    persistence
        .set_local_alias("session-1", "My name")
        .await
        .unwrap();
    // A background title that passed its check before the rename landed.
    persistence
        .enqueue_event(title_record(1, "local_title_generated", "Generated"))
        .unwrap();
    persistence.flush_session("session-1").await.unwrap();
    let metadata = persistence.metadata("session-1").unwrap();
    assert_eq!(metadata.title.as_deref(), Some("My name"));
    assert_eq!(metadata.title_source, Some(TitleSource::LocalAlias));
    persistence.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_alias_survives_a_restart() {
    let (root, persistence) = project_chat().await;
    persistence
        .set_local_alias("session-1", "Kept name")
        .await
        .unwrap();
    persistence
        .finalize_session("session-1", PersistedSessionStatus::Closed)
        .await
        .unwrap();
    drop(persistence);

    let reopened = SessionPersistence::open(root.path().join("store"))
        .await
        .unwrap();
    let metadata = reopened.metadata("session-1").unwrap();
    assert_eq!(metadata.title.as_deref(), Some("Kept name"));
    assert_eq!(metadata.title_source, Some(TitleSource::LocalAlias));
    reopened.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_closed_chat_is_renamed_on_disk_before_the_reply() {
    let (root, persistence) = project_chat().await;
    persistence
        .finalize_session("session-1", PersistedSessionStatus::Closed)
        .await
        .unwrap();
    // No writer now: the rename takes the inline write.
    let renamed = persistence
        .set_local_alias("session-1", "Closed name")
        .await
        .unwrap();
    // On disk before anything else runs: no later shutdown or reopen may be
    // what writes it.
    let on_disk: serde_json::Value = serde_json::from_slice(
        &fs::read(
            root.path()
                .join("store")
                .join(&renamed.storage_key)
                .join(METADATA_FILE),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(on_disk["title"], "Closed name");
    assert_eq!(on_disk["titleSource"], "local_alias");
    // A resume after the rename reopens on the stored alias.
    persistence.reopen_writer("session-1").await.unwrap();
    assert_eq!(
        persistence.metadata("session-1").unwrap().title.as_deref(),
        Some("Closed name")
    );
    persistence.shutdown().await.unwrap();
    drop(persistence);

    let reopened = SessionPersistence::open(root.path().join("store"))
        .await
        .unwrap();
    let metadata = reopened.metadata("session-1").unwrap();
    assert_eq!(metadata.title.as_deref(), Some("Closed name"));
    assert_eq!(metadata.title_source, Some(TitleSource::LocalAlias));
    reopened.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_blank_title_or_unknown_chat_is_refused() {
    let (_root, persistence) = project_chat().await;
    assert!(persistence
        .set_local_alias("session-1", "  \n ")
        .await
        .is_err());
    assert!(matches!(
        persistence.set_local_alias("missing", "Name").await,
        Err(SessionPersistenceError::SessionNotFound)
    ));
    persistence.shutdown().await.unwrap();
}

#[test]
fn the_alias_normalizer_keeps_what_the_user_typed() {
    assert_eq!(normalize_alias("  Title: Q4 \nsecond line"), "Title: Q4");
    assert_eq!(
        normalize_alias("\n\n  What should we do?"),
        "What should we do?"
    );
    assert_eq!(normalize_alias("a\u{0007}b"), "ab");
    assert_eq!(normalize_alias(" \t\r\n"), "");
}
