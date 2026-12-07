use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-sessions-cwd-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

async fn open(root: &Path) -> Arc<SessionPersistence> {
    SessionPersistence::open(root.join("store")).await.unwrap()
}

async fn register(persistence: &SessionPersistence, cwd: PathBuf) -> SessionMetadata {
    fs::create_dir_all(&cwd).unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: "session-cwd-1".to_string(),
            stable_agent_namespace: Some("opencode".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn update_session_cwd_persists_to_metadata_index_and_survives_reopen() {
    let root = temp_dir("persist");
    let main_cwd = root.join("main-repo");
    let worktree_cwd = root.join("worktree-dir");
    fs::create_dir_all(&worktree_cwd).unwrap();

    let persistence = open(&root).await;
    let initial = register(&persistence, main_cwd).await;
    assert_ne!(initial.cwd, worktree_cwd.to_string_lossy());

    let updated = persistence
        .update_session_cwd("session-cwd-1", &worktree_cwd.to_string_lossy())
        .await
        .unwrap();
    assert!(updated);

    let expected = worktree_cwd.to_string_lossy().to_string();
    assert_eq!(persistence.metadata("session-cwd-1").unwrap().cwd, expected);
    assert_eq!(persistence.list_sessions()[0].cwd, expected);

    // Reopen from disk to verify both metadata.json and sessions.json persisted.
    persistence.shutdown().await.unwrap();
    let reopened = open(&root).await;
    assert_eq!(reopened.metadata("session-cwd-1").unwrap().cwd, expected);
    assert_eq!(reopened.list_sessions()[0].cwd, expected);

    reopened.shutdown().await.unwrap();
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn update_session_cwd_strips_verbatim_prefix_and_is_idempotent() {
    let root = temp_dir("verbatim");
    let main_cwd = root.join("main-repo");
    let persistence = open(&root).await;
    register(&persistence, main_cwd).await;

    let verbatim = r"\\?\D:\Users\Folder\to\UserWorktree";
    let expected = r"D:\Users\Folder\to\UserWorktree";

    assert!(persistence
        .update_session_cwd("session-cwd-1", verbatim)
        .await
        .unwrap());
    assert_eq!(persistence.metadata("session-cwd-1").unwrap().cwd, expected);

    // Second update with the same normalized cwd is a no-op.
    assert!(!persistence
        .update_session_cwd("session-cwd-1", expected)
        .await
        .unwrap());

    persistence.shutdown().await.unwrap();
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn update_session_cwd_ignores_unknown_session_and_empty_cwd() {
    let root = temp_dir("noop");
    let main_cwd = root.join("main-repo");
    let persistence = open(&root).await;
    let initial = register(&persistence, main_cwd).await;

    assert!(!persistence
        .update_session_cwd("unknown-session", "/tmp/worktree")
        .await
        .unwrap());
    assert!(!persistence
        .update_session_cwd("session-cwd-1", "   ")
        .await
        .unwrap());
    assert_eq!(
        persistence.metadata("session-cwd-1").unwrap().cwd,
        initial.cwd
    );

    persistence.shutdown().await.unwrap();
    let _ = fs::remove_dir_all(&root);
}
