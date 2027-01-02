use serde_json::json;

use super::*;

fn record(seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "fork".into(),
        seq,
        type_: type_.into(),
        recorded_at: 1_000 + seq,
        payload,
    }
}

async fn source(dir: &Path) -> (Arc<SessionPersistence>, SessionMetadata) {
    let store = SessionPersistence::open(dir.join("store")).await.unwrap();
    store
        .register_session(SessionRegistration {
            session_id: "source".into(),
            stable_agent_namespace: Some("config:claude".into()),
            runtime_agent_id: Some("runtime".into()),
            project_id: Some("p".into()),
            cwd: dir.to_path_buf(),
            worktree_path: Some("/w".into()),
            worktree_branch: Some("chat/1".into()),
            worktree_created: true,
            model: Some(SessionModelSnapshot {
                model_id: "opus".into(),
                model_name: "Opus".into(),
            }),
            started_by: Some("parent".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    store
        .set_chat_mcp_server_ids("source", Some(vec!["gh".into()]))
        .await
        .unwrap();
    let source = store.set_local_alias("source", "Plan").await.unwrap();
    (store, source)
}

fn history() -> Vec<PersistedEventRecord> {
    vec![
        record(
            1,
            "user_prompt",
            json!({ "sessionId": "fork", "turnId": "t", "content": [{ "type": "text", "text": "hi" }] }),
        ),
        record(
            2,
            "tool_call",
            json!({ "sessionId": "fork", "toolCall": { "toolCallId": "c", "kind": "read", "status": "pending" } }),
        ),
        record(
            3,
            "message_chunk",
            json!({ "sessionId": "fork", "role": "agent", "content": { "type": "text", "text": "yo" } }),
        ),
        record(
            4,
            "prompt_complete",
            json!({ "sessionId": "fork", "turnId": "t", "stopReason": "end_turn" }),
        ),
    ]
}

#[tokio::test]
async fn a_fork_is_a_closed_chat_of_its_own_that_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (store, source) = source(dir.path()).await;
    let fork = store
        .register_fork(&source, "fork", Some("cmd".into()), history())
        .await
        .unwrap();
    assert_eq!(fork.status, PersistedSessionStatus::Closed);
    assert_eq!(fork.project_id, source.project_id);
    assert_eq!(fork.cwd, source.cwd);
    assert_eq!(fork.stable_agent_namespace, source.stable_agent_namespace);
    assert_eq!(fork.model_id.as_deref(), Some("opus"));
    assert_eq!(fork.mcp_server_ids, source.mcp_server_ids);
    assert_eq!(fork.worktree_path, source.worktree_path);
    assert_eq!(fork.worktree_branch_source, None);
    assert_eq!(
        (fork.runtime_agent_id.clone(), fork.started_by.clone()),
        (None, None)
    );
    assert_eq!(fork.title.as_deref(), Some("Plan (fork)"));
    assert_eq!(fork.title_source, Some(TitleSource::LocalAlias));
    assert_eq!(fork.message_count, 2);
    assert!(fork.last_activity_at > 2_000);
    assert_ne!(fork.log_epoch, source.log_epoch);
    let records = store.replay_after("fork", 0).unwrap();
    assert_eq!(records.len(), 5, "the open tool call was ended");
    assert_eq!(records[4].payload["update"]["status"], "failed");
    assert_eq!(
        store.find_session_by_command_id("cmd").unwrap().session_id,
        "fork"
    );

    store.shutdown().await.unwrap();
    drop(store);
    let again = SessionPersistence::open(dir.path().join("store"))
        .await
        .unwrap();
    assert_eq!(again.metadata("fork").unwrap().last_seq, 5);
    assert_eq!(
        again.find_session_by_command_id("cmd").unwrap().session_id,
        "fork"
    );
    again.reopen_writer("fork").await.unwrap();
}

#[tokio::test]
async fn a_known_id_is_refused_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (store, source) = source(dir.path()).await;
    store
        .register_fork(&source, "fork", None, history())
        .await
        .unwrap();
    let count = || fs::read_dir(dir.path().join("store")).unwrap().count();
    let before = count();
    assert!(store
        .register_fork(&source, "fork", None, history())
        .await
        .is_err());
    assert_eq!(count(), before);
    assert_eq!(store.replay_after("fork", 0).unwrap().len(), 5);
}

#[test]
fn titles_name_the_fork_once() {
    assert_eq!(fork_title("Plan"), "Plan (fork)");
    assert_eq!(fork_title("Plan (fork)"), "Plan (fork)");
    let long = fork_title(&"x".repeat(200));
    assert_eq!(long.chars().count(), MAX_ALIAS_CHARS);
    assert!(long.ends_with(" (fork)"));
}
