use super::*;
use crate::acp::claude_accounts::usage::ClaudeRateLimit;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::events::{PlanUpdateEvent, UsageCostEvent, UsageUpdateEvent};
use agent_client_protocol::schema::v1::{Plan, PlanEntry, PlanEntryPriority, PlanEntryStatus};
use serde_json::json;

const CHAT: &str = "session-1";

async fn register(persistence: &SessionPersistence, root: &Path, session_id: &str) {
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: session_id.to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
}

async fn open(root: &Path) -> Arc<SessionPersistence> {
    SessionPersistence::open(root.join("store")).await.unwrap()
}

/// A store in a fresh folder with [`CHAT`] registered.
async fn chat() -> (tempfile::TempDir, Arc<SessionPersistence>) {
    let root = tempfile::tempdir().unwrap();
    let persistence = open(root.path()).await;
    register(&persistence, root.path(), CHAT).await;
    (root, persistence)
}

fn enqueue(
    persistence: &SessionPersistence,
    session_id: &str,
    seq: u64,
    type_: &str,
    payload: Value,
) {
    persistence
        .enqueue_event(PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            seq,
            type_: type_.to_string(),
            recorded_at: 1_000 + seq,
            payload,
        })
        .unwrap();
}

/// The event the host emits, with everything it can carry when `full`.
fn usage_event(session_id: &str, used: u64, full: bool) -> Value {
    let limit = || ClaudeRateLimit {
        status: "allowed_warning".to_string(),
        resets_at: Some(1_760_360_399),
        kind: Some("five_hour".to_string()),
        percent: Some(83.0),
        overage_in_use: false,
    };
    serde_json::to_value(UsageUpdateEvent {
        agent_id: AgentId("runtime-1".to_string()),
        session_id: SessionId::new(session_id),
        used,
        size: 200_000,
        cost: full.then(|| UsageCostEvent {
            amount: 0.25,
            currency: "USD".to_string(),
        }),
        rate_limit: full.then(limit),
        limit_reached: full.then(limit),
    })
    .unwrap()
}

fn plan_event(session_id: &str, entries: Vec<PlanEntry>) -> Value {
    serde_json::to_value(PlanUpdateEvent {
        agent_id: AgentId("runtime-1".to_string()),
        session_id: SessionId::new(session_id),
        plan: Plan::new(entries),
    })
    .unwrap()
}

fn two_steps() -> Vec<PlanEntry> {
    vec![
        PlanEntry::new(
            "Read the code",
            PlanEntryPriority::High,
            PlanEntryStatus::Completed,
        ),
        PlanEntry::new(
            "Write the fix",
            PlanEntryPriority::Medium,
            PlanEntryStatus::InProgress,
        ),
    ]
}

/// Ten turns of three records and two messages each, from `first_seq`.
fn enqueue_turns(persistence: &SessionPersistence, session_id: &str, first_seq: u64) {
    for turn in 0..10 {
        let seq = first_seq + turn * 3;
        let turn_id = format!("turn-{seq}");
        for (seq, type_, payload) in [
            (
                seq,
                "user_prompt",
                json!({"turnId": turn_id, "content": [{"type": "text", "text": "prompt"}]}),
            ),
            (
                seq + 1,
                "message_chunk",
                json!({"role": "agent", "content": {"type": "text", "text": "reply"}}),
            ),
            (
                seq + 2,
                "prompt_complete",
                json!({"turnId": turn_id, "stopReason": "end_turn"}),
            ),
        ] {
            enqueue(persistence, session_id, seq, type_, payload);
        }
    }
}

/// Usage at 1, a plan at 2, then ten turns (seq 3..=32).
fn enqueue_progress_then_turns(persistence: &SessionPersistence) {
    enqueue(
        persistence,
        CHAT,
        1,
        "usage_update",
        usage_event(CHAT, 62_000, true),
    );
    enqueue(
        persistence,
        CHAT,
        2,
        "plan_update",
        plan_event(CHAT, two_steps()),
    );
    enqueue_turns(persistence, CHAT, 3);
}

/// `usage` and `plan` of a payload as a client reads them, `null` when the key
/// is absent.
fn progress_of(payload: &impl serde::Serialize) -> Value {
    let wire = serde_json::to_value(payload).unwrap();
    json!({"usage": wire.get("usage"), "plan": wire.get("plan")})
}

/// What both payload requests answer for the chat: the last four messages, and
/// the whole chat.
async fn both_payloads(persistence: &Arc<SessionPersistence>, session_id: &str) -> [Value; 2] {
    let tail = persistence
        .session_payload_tail_async(session_id, 4)
        .await
        .unwrap();
    let whole = persistence.session_payload_async(session_id).await.unwrap();
    [progress_of(&tail), progress_of(&whole)]
}

fn logged_progress() -> Value {
    json!({
        "usage": {
            "used": 62000,
            "size": 200000,
            "cost": {"amount": 0.25, "currency": "USD"},
            "seq": 1,
        },
        "plan": {
            "entries": [
                {"content": "Read the code", "priority": "high", "status": "completed"},
                {"content": "Write the fix", "priority": "medium", "status": "in_progress"},
            ],
            "seq": 2,
        },
    })
}

#[tokio::test]
async fn both_payloads_carry_usage_and_plan_recorded_before_the_tail() {
    let (_root, persistence) = chat().await;
    enqueue_progress_then_turns(&persistence);

    let tail = persistence
        .session_payload_tail_async(CHAT, 4)
        .await
        .unwrap();
    assert!(
        tail.messages[0].seq > 2,
        "the window starts after both records"
    );
    assert_eq!(
        both_payloads(&persistence, CHAT).await,
        [logged_progress(), logged_progress()]
    );
}

#[tokio::test]
async fn after_a_restart_the_log_answers() {
    let (root, persistence) = chat().await;
    enqueue_progress_then_turns(&persistence);
    persistence.shutdown().await.unwrap();
    drop(persistence);

    let reopened = open(root.path()).await;
    assert_eq!(
        both_payloads(&reopened, CHAT).await,
        [logged_progress(), logged_progress()]
    );
}

#[tokio::test]
async fn a_chat_that_never_reported_has_neither_key() {
    let (_root, persistence) = chat().await;
    enqueue_turns(&persistence, CHAT, 1);

    let tail = persistence
        .session_payload_tail_async(CHAT, 4)
        .await
        .unwrap();
    let whole = persistence.session_payload_async(CHAT).await.unwrap();
    for wire in [
        serde_json::to_value(tail).unwrap(),
        serde_json::to_value(whole).unwrap(),
    ] {
        assert!(wire.get("usage").is_none(), "{wire}");
        assert!(wire.get("plan").is_none(), "{wire}");
    }
}

#[tokio::test]
async fn an_emptied_plan_is_sent_empty() {
    let (root, persistence) = chat().await;
    enqueue_progress_then_turns(&persistence);
    enqueue(
        &persistence,
        CHAT,
        33,
        "plan_update",
        plan_event(CHAT, Vec::new()),
    );
    enqueue(
        &persistence,
        CHAT,
        34,
        "usage_update",
        usage_event(CHAT, 70_000, false),
    );
    let expected = json!({
        "usage": {"used": 70000, "size": 200000, "seq": 34},
        "plan": {"entries": [], "seq": 33},
    });
    assert_eq!(
        both_payloads(&persistence, CHAT).await,
        [expected.clone(), expected.clone()]
    );

    persistence.shutdown().await.unwrap();
    drop(persistence);
    let reopened = open(root.path()).await;
    assert_eq!(
        both_payloads(&reopened, CHAT).await,
        [expected.clone(), expected]
    );
}

/// An agent reports a plan limit with 0 tokens. Live clients keep the count
/// they have, so a chat that is opened later gets that count too.
#[tokio::test]
async fn a_report_without_tokens_keeps_the_last_count() {
    let (root, persistence) = chat().await;
    enqueue_progress_then_turns(&persistence);
    enqueue(
        &persistence,
        CHAT,
        33,
        "usage_update",
        json!({
            "agentId": "runtime-1",
            "sessionId": CHAT,
            "used": 0,
            "size": 0,
            "limitReached": {"status": "rejected", "overageInUse": false},
        }),
    );
    assert_eq!(
        both_payloads(&persistence, CHAT).await,
        [logged_progress(), logged_progress()]
    );

    persistence.shutdown().await.unwrap();
    drop(persistence);
    let reopened = open(root.path()).await;
    assert_eq!(
        both_payloads(&reopened, CHAT).await,
        [logged_progress(), logged_progress()]
    );
}

/// The first read after a restart has scanned the log but not cached it when
/// the agent reports: the newer usage wins, the logged plan stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_report_that_races_the_first_read_wins() {
    let (root, persistence) = chat().await;
    enqueue_progress_then_turns(&persistence);
    persistence.shutdown().await.unwrap();
    drop(persistence);

    let reopened = open(root.path()).await;
    reopened.reopen_writer(CHAT).await.unwrap();
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let hook = ReplayTestHook::new(entered_tx);
    reopened.set_cache_scan_test_hook(Arc::clone(&hook));
    let reader = {
        let reopened = Arc::clone(&reopened);
        tokio::spawn(async move { reopened.last_progress_async(CHAT).await.unwrap() })
    };
    tokio::task::spawn_blocking(move || entered_rx.recv())
        .await
        .unwrap()
        .expect("the scan paused before it seeded the cache");
    enqueue(
        &reopened,
        CHAT,
        33,
        "usage_update",
        usage_event(CHAT, 70_000, false),
    );
    reopened.flush_session(CHAT).await.unwrap();
    hook.release();

    let expected = json!({
        "usage": {"used": 70000, "size": 200000, "seq": 33},
        "plan": logged_progress()["plan"],
    });
    assert_eq!(progress_of(&reader.await.unwrap()), expected);
    assert_eq!(
        both_payloads(&reopened, CHAT).await,
        [expected.clone(), expected]
    );
    reopened.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_chat_that_continues_under_a_new_id_has_its_own_values() {
    let (root, persistence) = chat().await;
    enqueue_progress_then_turns(&persistence);
    register(&persistence, root.path(), "session-2").await;
    enqueue(
        &persistence,
        CHAT,
        33,
        "agent_switch",
        json!({
            "sessionId": CHAT,
            "fromConfigId": "one",
            "toConfigId": "two",
            "newSessionId": "session-2",
            "summaryText": "Handoff summary",
        }),
    );
    persistence
        .note_continued_from("session-2", CHAT)
        .await
        .unwrap();
    enqueue_turns(&persistence, "session-2", 1);
    let nothing = json!({"usage": null, "plan": null});
    assert_eq!(
        both_payloads(&persistence, "session-2").await,
        [nothing.clone(), nothing]
    );

    enqueue(
        &persistence,
        "session-2",
        31,
        "usage_update",
        usage_event("session-2", 9_000, false),
    );
    let own = json!({"usage": {"used": 9000, "size": 200000, "seq": 31}, "plan": null});
    assert_eq!(
        both_payloads(&persistence, "session-2").await,
        [own.clone(), own]
    );
    assert_eq!(
        both_payloads(&persistence, CHAT).await,
        [logged_progress(), logged_progress()]
    );
}

#[tokio::test]
async fn a_page_of_older_messages_carries_neither() {
    let (_root, persistence) = chat().await;
    enqueue_progress_then_turns(&persistence);

    let page = persistence
        .session_payload_before_async(CHAT, 9, 50)
        .await
        .unwrap();
    assert_eq!(page.messages[0].seq, 3, "the page reaches both records");
    assert_eq!(progress_of(&page), json!({"usage": null, "plan": null}));
}
