use std::collections::HashMap;

use super::*;
use crate::acp::config::AgentConfig;
use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
use crate::web::WsRelaySink;

/// An agent that holds past sessions, like the Claude adapter does for the
/// chats of the Claude Code CLI. `cc-ok` replays a two-turn chat with a tool
/// call, `cc-empty` replays nothing and `cc-fail` fails the load.
const MOCK_AGENT: &str = r#"
import json, os, sys, threading, time

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def update(sid, body):
    send({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": sid, "update": body}})

def chunk(sid, kind, text):
    update(sid, {"sessionUpdate": kind, "content": {"type": "text", "text": text}})

reopened = []
loads = {}
created = 0
for line in sys.stdin:
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    params = msg.get("params", {})
    sid = params.get("sessionId")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1,
            "agentCapabilities": {"loadSession": True,
                                  "sessionCapabilities": {"close": {}, "resume": {}, "list": {}}},
            "authMethods": []}})
    elif method == "session/load":
        if sid == "cc-fail":
            send({"jsonrpc": "2.0", "id": rid,
                  "error": {"code": -32603, "message": "cannot read the transcript"}})
            continue
        if sid == "cc-overtaken":
            # Works on the load and the close at once, and ends the load last.
            def late(rid=rid, sid=sid):
                time.sleep(2.5)
                send({"jsonrpc": "2.0", "id": rid, "result": {}})
            threading.Thread(target=late).start()
            continue
        loads[sid] = loads.get(sid, 0) + 1
        if sid == "cc-slow" and loads[sid] == 1:
            # Answers late, after the import gave up on it.
            time.sleep(2.5)
        if sid == "cc-slow":
            chunk(sid, "user_message_chunk", "question")
            chunk(sid, "agent_message_chunk", "answer")
        if sid == "cc-long":
            # Longer than the limit in all, but never silent for that long.
            for word in range(6):
                chunk(sid, "user_message_chunk", "question %d" % word)
                chunk(sid, "agent_message_chunk", "answer")
                time.sleep(0.4)
        if sid == "cc-stall":
            chunk(sid, "user_message_chunk", "first question")
            chunk(sid, "agent_message_chunk", "half an ans")
            time.sleep(3)
        if sid == "cc-ok":
            chunk(sid, "user_message_chunk", "fix the build")
            chunk(sid, "agent_thought_chunk", "thinking")
            chunk(sid, "agent_message_chunk", "looking at it")
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": "t1",
                         "title": "Edit build.rs", "kind": "edit", "status": "pending",
                         "locations": [{"path": "/tmp/build.rs"}]})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": "t1",
                         "status": "completed"})
            chunk(sid, "agent_message_chunk", "fixed")
            chunk(sid, "user_message_chunk", "thanks")
            chunk(sid, "agent_message_chunk", "welcome")
        reopened.append(sid)
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/new":
        created += 1
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "made-%d" % created}})
    elif method == "session/list":
        made = ["made-%d" % (n + 1) for n in range(created)]
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessions": [
            {"sessionId": sid, "cwd": params.get("cwd", "/")} for sid in ["cc-ok"] + made]}})
    elif method == "session/resume":
        if sid not in reopened:
            send({"jsonrpc": "2.0", "id": rid,
                  "error": {"code": -32602, "message": "session was never loaded"}})
            continue
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/close":
        with open(os.path.join(os.path.dirname(__file__), "closes"), "a") as closes:
            closes.write(sid + "\n")
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
"#;

struct Harness {
    acp: Arc<AcpManager>,
    persistence: Arc<SessionPersistence>,
    agent_id: AgentId,
    dir: PathBuf,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Harness {
    async fn start() -> Option<Self> {
        let Some(python) = find_python() else {
            if std::env::var(SKIP_ENV).as_deref() == Ok("1") {
                eprintln!("SKIP agent_session_import_tests: no python interpreter ({SKIP_ENV}=1)");
                return None;
            }
            panic!("agent_session_import_tests need `python3`; set {SKIP_ENV}=1 to skip them");
        };
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("termul-import-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("mock_agent.py");
        std::fs::write(&script, MOCK_AGENT).unwrap();
        let persistence = SessionPersistence::open(dir.join("sessions"))
            .await
            .expect("open session persistence");
        let relay = Arc::new(WsRelaySink::with_persistence(64, persistence.clone()));
        let acp = Arc::new(AcpManager::with_persistence(
            vec![relay.clone()],
            persistence.clone(),
        ));
        let spawned = acp
            .spawn(AgentConfig {
                config_id: Some("mock".to_string()),
                name: "mock-agent".to_string(),
                command: python.to_string(),
                args: vec!["-u".to_string(), script.to_string_lossy().to_string()],
                env: HashMap::new(),
                allow_terminal: false,
            })
            .await
            .expect("mock agent initializes");
        Some(Self {
            acp,
            persistence,
            agent_id: spawned.agent_id,
            dir,
            _serial: serial,
        })
    }

    fn request(&self, session_id: &str) -> ImportAgentSessionRequest {
        ImportAgentSessionRequest {
            agent_id: self.agent_id.clone(),
            session_id: session_id.to_string(),
            cwd: self.dir.to_string_lossy().to_string(),
            title: Some("Build fix".to_string()),
            updated_at: Some(1_700_000_000_000),
            project_id: Some("project-1".to_string()),
            worktree_path: None,
            worktree_branch: None,
        }
    }

    async fn import(&self, session_id: &str) -> Result<SessionMetadata, ImportAgentSessionError> {
        import_agent_session(&self.acp, &self.persistence, self.request(session_id)).await
    }

    async fn finish(self) {
        let _ = self.acp.kill(&self.agent_id).await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_imported_session_keeps_the_history_the_agent_replays() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let metadata = h.import("cc-ok").await.expect("import");

    assert_eq!(metadata.status, PersistedSessionStatus::Closed);
    assert!(
        !metadata.discovered,
        "an imported session is the chat's own"
    );
    assert_eq!(metadata.title.as_deref(), Some("Build fix"));
    assert_eq!(metadata.project_id.as_deref(), Some("project-1"));
    assert_eq!(
        metadata.stable_agent_namespace.as_deref(),
        Some("config:mock")
    );

    let payload = h.persistence.session_payload_async("cc-ok").await.unwrap();
    let payload = serde_json::to_value(&payload).unwrap();
    let messages = payload["messages"].as_array().unwrap();
    let roles: Vec<(&str, String)> = messages
        .iter()
        .map(|message| {
            let text = message["blocks"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string();
            (message["role"].as_str().unwrap(), text)
        })
        .collect();
    assert_eq!(
        roles,
        vec![
            ("user", "fix the build".to_string()),
            ("thought", "thinking".to_string()),
            ("agent", "looking at it".to_string()),
            ("agent", "fixed".to_string()),
            ("user", "thanks".to_string()),
            ("agent", "welcome".to_string()),
        ],
        "{payload}"
    );
    let tool_calls = payload["toolCalls"].as_array().expect("tool calls");
    assert_eq!(tool_calls.len(), 1, "{payload}");
    assert_eq!(tool_calls[0]["kind"], "edit");
    assert_eq!(tool_calls[0]["status"], "completed");
    assert_eq!(
        metadata.last_activity_at, 1_700_000_000_000,
        "the chat keeps the time the original ran"
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_chat_lists_an_imported_session_and_resumes_it_on_the_agent() {
    let Some(h) = Harness::start().await else {
        return;
    };
    h.import("cc-ok").await.expect("import");

    let listed = h.persistence.list_sessions();
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].discovered);

    h.acp
        .resume_session(
            &h.agent_id,
            SessionId("cc-ok".to_string()),
            h.dir.to_string_lossy().to_string(),
            Vec::new(),
            Some(Vec::new()),
        )
        .await
        .expect("an imported session resumes on the agent that loaded it");
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn importing_a_session_twice_is_refused_and_keeps_the_first_copy() {
    let Some(h) = Harness::start().await else {
        return;
    };
    h.import("cc-ok").await.expect("first import");
    let again = h.import("cc-ok").await;

    assert!(
        matches!(again, Err(ImportAgentSessionError::AlreadyKnown)),
        "{again:?}"
    );
    assert_eq!(h.persistence.metadata("cc-ok").unwrap().message_count, 6);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_replays_nothing_leaves_no_session_behind() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let result = h.import("cc-empty").await;

    assert!(
        matches!(result, Err(ImportAgentSessionError::Empty)),
        "{result:?}"
    );
    assert!(h.persistence.metadata("cc-empty").is_err());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_load_leaves_no_session_behind() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let result = h.import("cc-fail").await;

    match result {
        Err(ImportAgentSessionError::Agent(message)) => {
            assert!(message.contains("cannot read the transcript"), "{message}");
        }
        other => panic!("expected an agent error, got {other:?}"),
    }
    assert!(h.persistence.metadata("cc-fail").is_err());
    assert!(h.persistence.list_sessions().is_empty());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_without_a_session_id_or_cwd_is_invalid() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let mut request = h.request("cc-ok");
    request.session_id = "  ".to_string();
    let result = import_agent_session(&h.acp, &h.persistence, request).await;
    assert!(
        matches!(result, Err(ImportAgentSessionError::Invalid(_))),
        "{result:?}"
    );

    let mut request = h.request("cc-ok");
    request.cwd = "  ".to_string();
    let result = import_agent_session(&h.acp, &h.persistence, request).await;
    assert!(
        matches!(result, Err(ImportAgentSessionError::Invalid(_))),
        "{result:?}"
    );
    assert!(!result.unwrap_err().registered_session());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_imports_of_one_session_at_once_keep_one_intact_copy() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let (first, second) = tokio::join!(h.import("cc-ok"), h.import("cc-ok"));

    let refused = [&first, &second]
        .into_iter()
        .filter(|result| matches!(result, Err(ImportAgentSessionError::AlreadyKnown)))
        .count();
    assert_eq!(refused, 1, "{first:?} / {second:?}");
    assert!(first.is_ok() != second.is_ok(), "{first:?} / {second:?}");
    assert_eq!(h.persistence.metadata("cc-ok").unwrap().message_count, 6);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_padded_project_id_is_stored_trimmed_and_a_future_time_is_not_trusted() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let mut request = h.request("cc-ok");
    request.project_id = Some("  project-1 ".to_string());
    request.updated_at = Some(u64::MAX);
    let metadata = import_agent_session(&h.acp, &h.persistence, request)
        .await
        .expect("import");

    assert_eq!(metadata.project_id.as_deref(), Some("project-1"));
    assert!(metadata.last_activity_at <= now_millis() + 300_000);
    assert!(metadata.created_at <= now_millis() + 300_000);
    h.finish().await;
}

/// A relay that cannot take a replayed update only marks the writer unhealthy,
/// so the import must read that flag after the flush and fail.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unhealthy_writer_after_the_flush_fails_the_import() {
    let dir = std::env::temp_dir().join(format!("termul-import-{}", uuid::Uuid::new_v4()));
    let persistence = SessionPersistence::open(dir.join("sessions"))
        .await
        .expect("open session persistence");
    let registration = SessionRegistration {
        session_id: "cc-writer".to_string(),
        stable_agent_namespace: Some("mock".to_string()),
        cwd: dir.clone(),
        ..Default::default()
    };
    persistence
        .register_imported_session(registration, now_millis(), None)
        .await
        .expect("register");

    flush_checked(&persistence, "cc-writer")
        .await
        .expect("a healthy writer passes");

    persistence.mark_writer_unhealthy_for_test("cc-writer", "writer stopped");
    let error = flush_checked(&persistence, "cc-writer")
        .await
        .expect_err("an unhealthy writer fails the import");
    assert!(
        matches!(error, ImportAgentSessionError::Persistence(_)),
        "{error:?}"
    );
    // Stop the session's writer before its directory goes away.
    let _ = persistence.delete_session("cc-writer").await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The relay cleanup of a failed import runs while the import still holds its
/// slot, so a retry cannot register the session before the cleanup ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_import_cleans_up_before_it_releases_its_slot() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let ran = std::sync::atomic::AtomicBool::new(false);
    let result =
        import_agent_session_with_cleanup(&h.acp, &h.persistence, h.request("cc-fail"), || async {
            assert!(
                ImportSlot::claim("cc-fail").is_none(),
                "the slot is released before the cleanup"
            );
            ran.store(true, std::sync::atomic::Ordering::SeqCst);
        })
        .await;
    assert!(
        matches!(result, Err(ImportAgentSessionError::Agent(_))),
        "{result:?}"
    );
    assert!(ran.load(std::sync::atomic::Ordering::SeqCst));
    assert!(ImportSlot::claim("cc-fail").is_some());
    h.finish().await;
}

#[test]
fn a_live_session_of_another_flow_keeps_its_relay_state() {
    let error = ImportAgentSessionError::Live("ACP_IMPORT_SESSION_LIVE: held".to_string());
    assert!(!error.registered_session());
    assert!(ImportAgentSessionError::Agent("load failed".to_string()).registered_session());
}

/// Sets the reopen limit to one second while it lives. The harness holds
/// `TIMEOUT_TEST_LOCK`, so no other test sees it.
struct ShortReopenLimit;

impl ShortReopenLimit {
    fn set() -> Self {
        crate::acp::manager::set_session_reopen_timeout_override(Some(1));
        Self
    }
}

impl Drop for ShortReopenLimit {
    fn drop(&mut self) {
        crate::acp::manager::set_session_reopen_timeout_override(None);
    }
}

/// The agent replays the history of a load it answers too late. A retry must
/// not take that history for its own, or the chat shows every message twice.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_after_a_timeout_never_records_the_history_twice() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let _limit = ShortReopenLimit::set();
    let first = h.import("cc-slow").await;
    assert!(
        matches!(&first, Err(ImportAgentSessionError::Agent(message)) if message.contains("timed out")),
        "{first:?}"
    );

    let while_loading = h.import("cc-slow").await;
    assert!(
        matches!(&while_loading, Err(ImportAgentSessionError::Agent(message))
            if message.starts_with("ACP_IMPORT_STILL_LOADING")),
        "{while_loading:?}"
    );
    assert!(h.persistence.list_sessions().is_empty());

    let mut again = while_loading;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        again = h.import("cc-slow").await;
        if again.is_ok() {
            break;
        }
    }
    let metadata = again.expect("the import works once the agent is through");
    assert_eq!(metadata.message_count, 2, "one question, one answer");
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_history_that_keeps_coming_is_imported_whole() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let _limit = ShortReopenLimit::set();
    let metadata = h.import("cc-long").await.expect("import");
    assert_eq!(metadata.message_count, 12);
    h.finish().await;
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A host that dies during an import leaves half a chat on disk. The next start
/// drops it, so the chat can be imported again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_after_a_crash_drops_the_unfinished_import_only() {
    let Some(h) = Harness::start().await else {
        return;
    };
    h.import("cc-ok").await.expect("a finished import");
    let (acp, store, request) = (h.acp.clone(), h.persistence.clone(), h.request("cc-stall"));
    let running = tokio::spawn(async move { import_agent_session(&acp, &store, request).await });
    while h.persistence.metadata("cc-stall").is_err() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;

    // What a host that is killed now leaves on disk.
    let root = h.dir.join("after-crash");
    copy_dir(&h.dir.join("sessions"), &root);
    let restarted = SessionPersistence::open(root.clone()).await.unwrap();

    assert!(restarted.metadata("cc-stall").is_err());
    let listed: Vec<String> = restarted
        .list_sessions()
        .into_iter()
        .map(|entry| entry.session_id)
        .collect();
    assert_eq!(listed, ["cc-ok"], "a finished import stays");
    assert_eq!(restarted.metadata("cc-ok").unwrap().message_count, 6);
    let folders = std::fs::read_dir(&root)
        .unwrap()
        .filter(|entry| entry.as_ref().unwrap().path().is_dir())
        .count();
    assert_eq!(folders, 1, "nothing of the unfinished import is left");

    running
        .await
        .unwrap()
        .expect("the running import is not disturbed");
    h.finish().await;
}

/// The agent answers a close before the load an import gave up on, so it holds
/// the session after all. The host closes it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_load_that_a_close_overtook_is_closed_again() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let _limit = ShortReopenLimit::set();
    let result = h.import("cc-overtaken").await;
    assert!(
        matches!(&result, Err(ImportAgentSessionError::Agent(message)) if message.contains("timed out")),
        "{result:?}"
    );
    // An error: the failed import took the chat out of the history. The agent
    // is asked all the same.
    let _ = h
        .acp
        .close_session(&h.agent_id, SessionId("cc-overtaken".to_string()))
        .await;

    let closes = || {
        let log = std::fs::read_to_string(h.dir.join("closes")).unwrap_or_default();
        log.lines().filter(|sid| *sid == "cc-overtaken").count()
    };
    assert_eq!(closes(), 1);
    for _ in 0..50 {
        if closes() > 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(closes(), 2, "the agent took the load after the close");
    h.finish().await;
}

/// Between the import's check and its registration another flow can register the
/// session. The import must not take it over, or its rollback would delete it.
#[tokio::test]
async fn a_session_registered_meanwhile_is_not_taken_over() {
    let dir = std::env::temp_dir().join(format!("termul-import-{}", uuid::Uuid::new_v4()));
    let persistence = SessionPersistence::open(dir.join("sessions"))
        .await
        .expect("open session persistence");
    let registration = || SessionRegistration {
        session_id: "cc-race".to_string(),
        stable_agent_namespace: Some("mock".to_string()),
        cwd: dir.clone(),
        ..Default::default()
    };
    persistence
        .register_discovered_session(registration(), Some("Theirs".to_string()), None)
        .await
        .expect("discovered");

    let registered = persistence
        .register_unfinished_import(registration(), now_millis(), Some("Ours".to_string()))
        .await
        .expect("register");
    assert!(!registered);
    let kept = persistence.metadata("cc-race").unwrap();
    assert_eq!(kept.title.as_deref(), Some("Theirs"));
    let _ = persistence.delete_session("cc-race").await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_imported_from_a_worktree_names_its_worktree() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let folder = h.dir.to_string_lossy().to_string();
    let mut request = h.request("cc-ok");
    request.worktree_path = Some(folder.clone());
    request.worktree_branch = Some("feat".to_string());
    let metadata = import_agent_session(&h.acp, &h.persistence, request)
        .await
        .expect("import");
    assert_eq!(metadata.worktree_path.as_deref(), Some(folder.as_str()));
    assert_eq!(metadata.worktree_branch.as_deref(), Some("feat"));
    assert!(
        h.persistence.worktree_branch_guard("cc-ok").is_err(),
        "the import did not create the worktree: it never renames its branch"
    );
    h.finish().await;
}

/// The agent lists the sessions Troupe opened for itself, such as the one that
/// wrote a commit message. The user never had those chats.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_listing_leaves_out_the_sessions_troupe_opened_for_itself() {
    let Some(h) = Harness::start().await else {
        return;
    };
    let folder = h.dir.to_string_lossy().to_string();
    let open = |ephemeral: bool| {
        h.acp.new_session_with_context(
            &h.agent_id,
            folder.clone(),
            Vec::new(),
            crate::acp::manager::SessionCreationContext {
                ephemeral,
                ..Default::default()
            },
        )
    };
    let listed = || async {
        let listed = h
            .acp
            .list_sessions(&h.agent_id, Some(folder.clone()), None)
            .await
            .expect("list");
        let ids = listed
            .sessions
            .iter()
            .map(|info| info.session_id.0.to_string());
        ids.collect::<Vec<_>>()
    };
    let own = open(true).await.expect("a session for Troupe").session_id;
    let chat = open(false).await.expect("a chat").session_id;
    assert_eq!(listed().await, ["cc-ok", chat.0.as_str()]);

    h.acp
        .dispose_ephemeral_session(&h.agent_id, own.clone())
        .await
        .expect("dispose");
    assert_eq!(
        listed().await,
        ["cc-ok", chat.0.as_str()],
        "nor once it is over"
    );

    let warm = open(true).await.expect("a warmed-up chat").session_id;
    h.acp
        .promote_session(&h.agent_id, warm.clone())
        .await
        .expect("promote");
    assert_eq!(listed().await, ["cc-ok", chat.0.as_str(), warm.0.as_str()]);
    h.finish().await;
}
