use super::*;
use serde_json::json;

const SESSION: &str = "session-1";
const DISPATCH: &str = "termul-subagent:sub-9f2c1a";

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-open-work-{label}-{}-{}",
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
            session_id: SESSION.to_string(),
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

fn record(activity: &str) -> Value {
    let mut record = json!({
        "id": "sub-9f2c1a",
        "rootSessionId": SESSION,
        "dispatchToolCallId": DISPATCH,
        "source": "orchestrated",
        "title": "Codex",
        "background": true,
        "activity": activity,
        "startedAt": 10,
        "caps": { "stop": "session-cancel", "transcript": "live", "liveProgress": true, "usage": true },
    });
    if activity == "idle" {
        record["end"] = json!({ "reason": "completed" });
        record["endedAt"] = json!(20);
    }
    record
}

fn tool_event(seq: u64, type_: &str, tool: Value) -> PersistedEventRecord {
    let key = if type_ == "tool_call" {
        "toolCall"
    } else {
        "update"
    };
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: SESSION.to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_000 + seq,
        payload: json!({ "agentId": "runtime-1", "sessionId": SESSION, key: tool }),
    }
}

fn enqueue(persistence: &SessionPersistence, records: Vec<PersistedEventRecord>) {
    for record in records {
        persistence.enqueue_event(record).unwrap();
    }
}

fn tool_log(persistence: &SessionPersistence) -> PathBuf {
    let metadata = persistence.metadata(SESSION).unwrap();
    persistence
        .inner
        .root
        .join(metadata.storage_key)
        .join(TOOL_CALLS_FILE)
}

async fn restart(persistence: Arc<SessionPersistence>, root: &Path) -> Arc<SessionPersistence> {
    persistence.shutdown().await.unwrap();
    drop(persistence);
    SessionPersistence::open(root.join("store")).await.unwrap()
}

/// A host death leaves a running orchestrated record, a running child call
/// and a pending call open. The next host start ends the record as
/// `unexplained` and marks both calls `failed`; a closed call is untouched.
#[tokio::test]
async fn host_start_ends_open_subagents_and_tool_calls() {
    let root = temp_dir("ends");
    let persistence = registered(&root).await;
    enqueue(
        &persistence,
        vec![
            tool_event(
                1,
                "tool_call",
                json!({ "toolCallId": DISPATCH, "kind": "think", "status": "in_progress",
                    "_meta": { "termul/subagent": record("running") } }),
            ),
            tool_event(
                2,
                "tool_call",
                json!({ "toolCallId": "call-child", "kind": "execute", "status": "in_progress",
                    "_meta": { "claudeCode": { "parentToolUseId": DISPATCH } } }),
            ),
            tool_event(3, "tool_call", json!({ "toolCallId": "call-pending" })),
            tool_event(
                4,
                "tool_call",
                json!({ "toolCallId": "call-done", "status": "in_progress" }),
            ),
            tool_event(
                5,
                "tool_call_update",
                json!({ "toolCallId": "call-done", "status": "completed" }),
            ),
        ],
    );
    let reopened = restart(persistence, &root).await;
    let ends: Vec<(u64, Value)> = reopened
        .replay_after(SESSION, 5)
        .unwrap()
        .into_iter()
        .map(|record| (record.seq, record.payload))
        .collect();
    let mut ended = record("running");
    ended["activity"] = json!("idle");
    ended["end"] = json!({
        "reason": "unexplained",
        "error": "Troupe restarted while this sub-agent was running; its outcome is unknown.",
    });
    let ended_at = ends[0].1["update"]["_meta"]["termul/subagent"]["endedAt"].clone();
    assert!(ended_at.as_u64().is_some_and(|at| at > 20));
    ended["endedAt"] = ended_at;
    assert_eq!(
        ends,
        vec![
            (
                6,
                json!({ "agentId": "runtime-1", "sessionId": SESSION, "update": {
                    "toolCallId": DISPATCH, "status": "completed",
                    "_meta": { "termul/subagent": ended } } }),
            ),
            (
                7,
                json!({ "agentId": "runtime-1", "sessionId": SESSION, "update": {
                    "toolCallId": "call-child", "status": "failed" } }),
            ),
            (
                8,
                json!({ "agentId": "runtime-1", "sessionId": SESSION, "update": {
                    "toolCallId": "call-pending", "status": "failed" } }),
            ),
        ]
    );
    let metadata = reopened.metadata(SESSION).unwrap();
    assert_eq!(metadata.last_seq, 8);
    assert_eq!(
        metadata.last_activity_at, 1_005,
        "the last real event's time, not the reconcile's"
    );
    assert_eq!(
        metadata.open_work_checkpoint,
        Some(fs::metadata(tool_log(&reopened)).unwrap().len())
    );
    let _ = fs::remove_dir_all(root);
}

/// A second host start finds the ends and writes nothing.
#[tokio::test]
async fn reconcile_is_idempotent() {
    let root = temp_dir("idempotent");
    let persistence = registered(&root).await;
    enqueue(
        &persistence,
        vec![tool_event(
            1,
            "tool_call",
            json!({ "toolCallId": DISPATCH, "status": "in_progress",
                "_meta": { "termul/subagent": record("requires_action") } }),
        )],
    );
    let first = restart(persistence, &root).await;
    assert_eq!(first.metadata(SESSION).unwrap().last_seq, 2);
    let log = tool_log(&first);
    let bytes = fs::read(&log).unwrap();

    let second = restart(first, &root).await;
    assert_eq!(second.metadata(SESSION).unwrap().last_seq, 2);
    assert_eq!(fs::read(&log).unwrap(), bytes);

    // Clearing the memo forces a full rescan, which still writes nothing.
    let mut metadata = second.metadata(SESSION).unwrap();
    metadata.open_work_checkpoint = None;
    let outcome = open_work::reconcile_open_work(&second.inner.root, &mut metadata, 99);
    assert_eq!((outcome.subagents, outcome.tool_calls), (0, 0));
    assert_eq!(metadata.last_seq, 2);
    assert_eq!(fs::read(&log).unwrap(), bytes);
    let _ = fs::remove_dir_all(root);
}

/// Settled records and closed calls are left byte for byte alone.
#[tokio::test]
async fn settled_work_is_untouched() {
    let root = temp_dir("settled");
    let persistence = registered(&root).await;
    enqueue(
        &persistence,
        vec![
            tool_event(
                1,
                "tool_call",
                json!({ "toolCallId": DISPATCH, "status": "in_progress",
                    "_meta": { "termul/subagent": record("running") } }),
            ),
            tool_event(
                2,
                "tool_call_update",
                json!({ "toolCallId": DISPATCH, "status": "completed",
                    "_meta": { "termul/subagent": record("idle") } }),
            ),
            tool_event(
                3,
                "tool_call",
                json!({ "toolCallId": "call-1", "status": "failed" }),
            ),
        ],
    );
    let log = tool_log(&persistence);
    let reopened = restart(persistence, &root).await;
    let bytes = fs::read(&log).unwrap();
    assert_eq!(reopened.metadata(SESSION).unwrap().last_seq, 3);
    assert_eq!(reopened.replay_after(SESSION, 3).unwrap(), Vec::new());
    assert_eq!(
        reopened.metadata(SESSION).unwrap().open_work_checkpoint,
        Some(bytes.len() as u64)
    );
    let _ = fs::remove_dir_all(root);
}

/// A log that grew past the memo is read only past it: work opened after the
/// checkpoint is ended, and nothing before it is rewritten.
#[tokio::test]
async fn a_grown_log_is_read_past_the_checkpoint() {
    let root = temp_dir("grown");
    let persistence = registered(&root).await;
    enqueue(
        &persistence,
        vec![tool_event(
            1,
            "tool_call",
            json!({ "toolCallId": "call-1", "status": "completed" }),
        )],
    );
    let first = restart(persistence, &root).await;
    let checkpoint = first.metadata(SESSION).unwrap().open_work_checkpoint;
    assert_eq!(
        checkpoint,
        Some(fs::metadata(tool_log(&first)).unwrap().len())
    );
    first.reopen_writer(SESSION).await.unwrap();
    enqueue(
        &first,
        vec![tool_event(
            2,
            "tool_call",
            json!({ "toolCallId": "call-2", "status": "pending" }),
        )],
    );
    let second = restart(first, &root).await;
    let ends: Vec<(u64, Value)> = second
        .replay_after(SESSION, 2)
        .unwrap()
        .into_iter()
        .map(|record| (record.seq, record.payload))
        .collect();
    assert_eq!(
        ends,
        vec![(
            3,
            json!({ "agentId": "runtime-1", "sessionId": SESSION, "update": {
                "toolCallId": "call-2", "status": "failed" } }),
        )]
    );
    let _ = fs::remove_dir_all(root);
}
