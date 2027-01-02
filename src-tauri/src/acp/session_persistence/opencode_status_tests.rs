//! What the log keeps of an OpenCode chat's status, and the fold by
//! `messageId`.

use serde_json::json;

use super::*;

const CHAT: &str = "session-1";

async fn open(root: &Path) -> Arc<SessionPersistence> {
    SessionPersistence::open(root.join("store")).await.unwrap()
}

async fn chat_of(namespace: &str) -> (tempfile::TempDir, Arc<SessionPersistence>) {
    let root = tempfile::tempdir().unwrap();
    let store = open(root.path()).await;
    let cwd = root.path().join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    store
        .register_session(SessionRegistration {
            session_id: CHAT.to_string(),
            stable_agent_namespace: Some(namespace.to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    (root, store)
}

fn record(seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: CHAT.to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_000 + seq,
        payload,
    }
}

async fn write(store: &SessionPersistence, records: Vec<(&str, Value)>) {
    let from = store.metadata(CHAT).unwrap().last_seq;
    for (n, (type_, payload)) in records.into_iter().enumerate() {
        store
            .enqueue_event(record(from + n as u64 + 1, type_, payload))
            .unwrap();
    }
    store.flush_session(CHAT).await.unwrap();
}

async fn restarted(root: &Path, store: Arc<SessionPersistence>) -> Arc<SessionPersistence> {
    store.shutdown().await.unwrap();
    drop(store);
    open(root).await
}

/// The tail and the whole payload.
async fn payloads(store: &Arc<SessionPersistence>) -> [Value; 2] {
    let tail = store.session_payload_tail_async(CHAT, 4).await.unwrap();
    let whole = store.session_payload_async(CHAT).await.unwrap();
    [json!(tail), json!(whole)]
}

fn prompt() -> (&'static str, Value) {
    (
        "user_prompt",
        json!({ "content": [{ "type": "text", "text": "First words" }] }),
    )
}

fn end() -> (&'static str, Value) {
    ("prompt_complete", json!({ "stopReason": "end_turn" }))
}

fn chunk(id: &str, text: &str) -> (&'static str, Value) {
    (
        "message_chunk",
        json!({ "role": "agent", "messageId": id, "splitById": true,
            "content": { "type": "text", "text": text } }),
    )
}

fn old_chunk(id: &str, text: &str) -> (&'static str, Value) {
    let (type_, mut payload) = chunk(id, text);
    payload.as_object_mut().unwrap().remove("splitById");
    (type_, payload)
}

fn turns() -> Vec<(&'static str, Value)> {
    (0..10)
        .flat_map(|n| [prompt(), chunk(&format!("t{n}"), "reply"), end()])
        .collect()
}

fn replies(payload: &Value) -> Vec<(String, Option<String>)> {
    payload["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "agent")
        .map(|m| {
            (
                m["blocks"][0]["text"].as_str().unwrap().to_string(),
                m["messageId"].as_str().map(str::to_string),
            )
        })
        .collect()
}

fn reply(text: &str, id: &str) -> (String, Option<String>) {
    (text.to_string(), Some(id.to_string()))
}

#[tokio::test]
async fn an_update_without_a_title_keeps_the_title() {
    let (_root, store) = chat_of("config:one").await;
    let marker = || {
        (
            "session_info_update",
            json!({ "sessionId": CHAT, "compaction": { "status": "started" } }),
        )
    };
    write(&store, vec![prompt(), marker()]).await;
    let metadata = store.metadata(CHAT).unwrap();
    assert_eq!(metadata.title.as_deref(), Some("First words"));
    assert_eq!(
        metadata.title_source,
        Some(TitleSource::DerivedFirstMessage)
    );

    let title = ("session_info_update", json!({ "title": "Named" }));
    write(&store, vec![title, marker()]).await;
    assert_eq!(
        store.metadata(CHAT).unwrap().title.as_deref(),
        Some("Named")
    );

    // An explicit `null` still clears it.
    write(
        &store,
        vec![("session_info_update", json!({ "title": null }))],
    )
    .await;
    assert_eq!(store.metadata(CHAT).unwrap().title, None);
}

#[tokio::test]
async fn history_splits_where_the_message_id_changes() {
    let (root, store) = chat_of("config:one").await;
    write(
        &store,
        vec![
            prompt(),
            chunk("a", "Part "),
            chunk("a", "one."),
            chunk("b", ""),
            chunk("b", "Part two."),
            old_chunk("x", "!"),
        ],
    )
    .await;
    let expected = [reply("Part one.", "a"), reply("Part two.!", "b")];
    for payload in payloads(&store).await {
        assert_eq!(replies(&payload), expected);
    }
    assert_eq!(store.metadata(CHAT).unwrap().message_count, 3);

    // The open run's id outlives the writer.
    let store = restarted(root.path(), store).await;
    store.reopen_writer(CHAT).await.unwrap();
    write(&store, vec![chunk("b", "?"), chunk("c", "Three.")]).await;
    let [_, whole] = payloads(&store).await;
    assert_eq!(
        replies(&whole)[1..],
        [reply("Part two.!?", "b"), reply("Three.", "c")]
    );
    assert_eq!(store.metadata(CHAT).unwrap().message_count, 4);
}

#[tokio::test]
async fn older_logs_fold_as_before() {
    let (_root, store) = chat_of("config:acp-registry:opencode").await;
    write(
        &store,
        vec![prompt(), old_chunk("a", "One."), old_chunk("b", "Two.")],
    )
    .await;
    let metadata = store.metadata(CHAT).unwrap();
    assert_eq!(metadata.message_count, 2);
    assert_eq!(metadata.fold_open_role.as_deref(), Some("agent"));
    let [_, whole] = payloads(&store).await;
    assert_eq!(replies(&whole), [("One.Two.".to_string(), None)]);
}

#[tokio::test]
async fn a_tail_inside_a_long_run_of_messages_is_whole() {
    let (_root, store) = chat_of("config:one").await;
    let mut log = vec![prompt()];
    for n in 0..30 {
        for _ in 0..3 {
            log.push(chunk(&format!("m{n}"), "x"));
        }
    }
    write(&store, log).await;
    let [tail, whole] = payloads(&store).await;
    let all = replies(&whole);
    assert_eq!(all.len(), 30);
    assert_eq!(replies(&tail), all[26..]);
    assert_eq!(store.metadata(CHAT).unwrap().message_count, 31);
}

#[test]
fn the_count_and_the_fold_agree_on_ids() {
    let kinds = [
        chunk("a", "x"),
        chunk("b", "y"),
        chunk("b", ""),
        old_chunk("a", "z"),
        end(),
    ];
    for seed in 0..625_usize {
        let mut log: Vec<_> = (0..4)
            .map(|n| {
                let (type_, payload) = kinds[(seed / 5_usize.pow(n)) % 5].clone();
                record(u64::from(n) + 1, type_, payload)
            })
            .collect();
        let (messages, _) = crate::acp::session_payload::fold_session_records(&log);
        let counts = fold_counts(&mut log);
        assert_eq!(counts.message_count, messages.len() as u64, "{log:?}");
        assert_eq!(
            FoldState::saved(counts.state.to_saved().as_deref()),
            counts.state
        );
    }
}

fn usage(marked: bool) -> (&'static str, Value) {
    let mut usage = json!({ "used": 500, "size": 1000 });
    if marked {
        usage["perTurn"] = json!(true);
        usage["stale"] = json!(true);
    }
    ("usage_update", usage)
}

fn goal(value: Value) -> (&'static str, Value) {
    (
        "session_info_update",
        json!({ "sessionId": CHAT, "goal": value }),
    )
}

fn ship() -> Value {
    json!({ "id": "g", "objective": "Ship", "status": "paused", "reason": "Why",
        "rounds": 3, "maxRounds": 50 })
}

#[tokio::test]
async fn the_last_goal_and_the_usage_marks_come_back() {
    let (root, store) = chat_of("config:one").await;
    let plan = ("plan_update", json!({ "plan": { "entries": [] } }));
    let mut log = vec![goal(ship()), usage(true), plan];
    log.extend(turns());
    write(&store, log).await;
    let store = restarted(root.path(), store).await;
    for payload in payloads(&store).await {
        assert_eq!(payload["goal"], ship());
        assert_eq!(payload["usage"]["perTurn"], true);
        assert_eq!(payload["usage"]["stale"], true);
    }

    store.reopen_writer(CHAT).await.unwrap();
    write(&store, vec![goal(Value::Null), usage(false)]).await;
    let store = restarted(root.path(), store).await;
    for payload in payloads(&store).await {
        assert!(payload.get("goal").is_none());
        assert!(payload["usage"].get("stale").is_none());
        assert!(payload["usage"].get("perTurn").is_none());
    }
}

#[tokio::test]
async fn usage_opencode_saved_earlier_reads_as_per_turn() {
    let (_root, store) = chat_of("config:acp-registry:opencode").await;
    let mut log = vec![usage(false)];
    log.extend(turns());
    write(&store, log).await;
    for payload in payloads(&store).await {
        assert_eq!(payload["usage"]["perTurn"], true);
    }
}
