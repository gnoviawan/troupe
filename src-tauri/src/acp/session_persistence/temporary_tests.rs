use super::*;

#[tokio::test]
async fn a_temporary_session_is_known_after_a_restart_until_it_becomes_a_chat() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("sessions");
    let store = SessionPersistence::open(root.clone()).await.unwrap();
    store.note_temporary_session("commit-1");
    store.note_temporary_session("warm-1");
    store.forget_temporary_session("warm-1");
    drop(store);

    let restarted = SessionPersistence::open(root.clone()).await.unwrap();
    assert!(restarted.is_temporary_session("commit-1"));
    assert!(!restarted.is_temporary_session("warm-1"));
    assert!(!restarted.is_temporary_session("someone-elses"));
    let text = std::fs::read_to_string(root.join(TEMPORARY_SESSIONS_FILE)).unwrap();
    assert_eq!(text, "commit-1\n", "the start compacts the file");
}

#[tokio::test]
async fn a_start_keeps_the_newest_ids_only() {
    let dir = tempfile::tempdir().unwrap();
    let ids: String = (0..MAX_TEMPORARY_SESSIONS + 2)
        .map(|n| format!("s-{n}\n"))
        .collect();
    std::fs::write(dir.path().join(TEMPORARY_SESSIONS_FILE), ids).unwrap();

    let store = SessionPersistence::open(dir.path().to_path_buf())
        .await
        .unwrap();
    assert!(!store.is_temporary_session("s-1"));
    assert!(store.is_temporary_session("s-2"));
    assert!(store.is_temporary_session(&format!("s-{}", MAX_TEMPORARY_SESSIONS + 1)));
}

#[tokio::test]
async fn an_id_that_would_not_read_back_is_not_noted() {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionPersistence::open(dir.path().to_path_buf())
        .await
        .unwrap();
    for id in ["", " padded", "-kept", "two\nlines"] {
        store.note_temporary_session(id);
        assert!(!store.is_temporary_session(id), "{id:?}");
    }
    assert!(!dir.path().join(TEMPORARY_SESSIONS_FILE).exists());
}

#[tokio::test]
async fn an_id_noted_after_a_cut_off_write_survives_the_next_restart() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(TEMPORARY_SESSIONS_FILE), "prior\npart").unwrap();

    let store = SessionPersistence::open(dir.path().to_path_buf())
        .await
        .unwrap();
    store.note_temporary_session("next");
    drop(store);

    let restarted = SessionPersistence::open(dir.path().to_path_buf())
        .await
        .unwrap();
    assert!(restarted.is_temporary_session("prior"));
    assert!(restarted.is_temporary_session("next"));
}
