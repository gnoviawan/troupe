//! A user rename (`LocalAlias`) of a project chat: stored, kept against a later
//! agent title, and kept across a restart.

use super::*;
use serde_json::json;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-rename-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

async fn project_chat(root: &Path) -> Arc<SessionPersistence> {
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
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
    persistence
}

fn agent_title(seq: u64, title: &str) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "session-1".to_string(),
        seq,
        type_: "session_info_update".to_string(),
        recorded_at: now_millis(),
        payload: json!({ "sessionId": "session-1", "title": title }),
    }
}

#[tokio::test]
async fn a_project_chat_takes_a_local_alias() {
    let root = temp_dir("project");
    let persistence = project_chat(&root).await;
    let renamed = persistence
        .set_local_alias("session-1", "  Fix the login bug  ")
        .await
        .unwrap();
    assert_eq!(renamed.title.as_deref(), Some("Fix the login bug"));
    assert_eq!(renamed.title_source, Some(TitleSource::LocalAlias));
    let listed = persistence.list_sessions();
    assert_eq!(listed[0].title.as_deref(), Some("Fix the login bug"));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_later_agent_title_does_not_replace_the_alias() {
    let root = temp_dir("agent-title");
    let persistence = project_chat(&root).await;
    persistence
        .enqueue_event(agent_title(1, "Agent pick"))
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
        .enqueue_event(agent_title(2, "Another agent pick"))
        .unwrap();
    persistence.flush_session("session-1").await.unwrap();
    let metadata = persistence.metadata("session-1").unwrap();
    assert_eq!(metadata.title.as_deref(), Some("My name"));
    assert_eq!(metadata.title_source, Some(TitleSource::LocalAlias));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn the_alias_survives_a_restart() {
    let root = temp_dir("restart");
    let persistence = project_chat(&root).await;
    persistence
        .set_local_alias("session-1", "Kept name")
        .await
        .unwrap();
    persistence
        .finalize_session("session-1", PersistedSessionStatus::Closed)
        .await
        .unwrap();
    drop(persistence);

    let reopened = SessionPersistence::open(root.join("store")).await.unwrap();
    let metadata = reopened.metadata("session-1").unwrap();
    assert_eq!(metadata.title.as_deref(), Some("Kept name"));
    assert_eq!(metadata.title_source, Some(TitleSource::LocalAlias));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_blank_title_or_unknown_chat_is_refused() {
    let root = temp_dir("refused");
    let persistence = project_chat(&root).await;
    assert!(persistence
        .set_local_alias("session-1", "   ")
        .await
        .is_err());
    assert!(matches!(
        persistence.set_local_alias("missing", "Name").await,
        Err(SessionPersistenceError::SessionNotFound)
    ));
    let _ = fs::remove_dir_all(root);
}
