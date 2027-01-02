//! Claude Agent ACP through the production connection: a scripted mock agent
//! (python3) answers as claude-agent-acp 0.120.1 does for the capabilities
//! and options it got.

use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest,
};
use crate::web::WsRelaySink;

const MOCK_AGENT: &str = r#"
import json, sys, time

journal = sys.argv[1]
caps, raw, opened = {}, [], 0
IMAGE = "A" * 200000

def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj, separators=(",", ":")) + "\n")
    sys.stdout.flush()

def update(body):
    send({"method": "session/update", "params": {"sessionId": sid, "update": body}})

def say(text):
    update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})

def sdk(message):
    if raw is True or any(f["type"] == message["type"] and f.get("subtype", message.get("subtype")) == message.get("subtype") for f in raw):
        send({"method": "_claude/sdkMessage", "params": {"sessionId": sid, "message": message}})

def result(origin="human"):
    sdk({"type": "result", "subtype": "success", "num_turns": 1, "is_error": False, "origin": {"kind": origin}})

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    with open(journal, "a") as f:
        f.write(json.dumps(msg) + "\n")
    if method == "initialize":
        caps = params.get("clientCapabilities", {}).get("session", {})
        send({"id": rid, "result": {"protocolVersion": 1, "agentCapabilities": {}, "authMethods": [],
              "agentInfo": {"name": "@agentclientprotocol/claude-agent-acp", "version": "0.120.1"}}})
    elif method == "session/new":
        opened += 1
        raw = ((params.get("_meta") or {}).get("claudeCode") or {}).get("emitRawSDKMessages", [])
        send({"id": rid, "result": {"sessionId": "mock-%d" % opened}})
    elif method == "session/prompt":
        sid = params["sessionId"]
        text = params["prompt"][0]["text"]
        if text == "notice":
            if "notices" in caps:
                update({"sessionUpdate": "notice", "severity": "warning", "title": "MCP server failed", "description": "Run /mcp."})
            else:
                say("\n\n> **MCP server failed:** Run /mcp.\n\n")
            say("answer")
        elif text == "compact":
            sdk({"type": "system", "subtype": "api_retry", "attempt": 2, "max_retries": 10, "retry_delay_ms": 1000, "error_status": 529, "error": "overloaded"})
            if "compaction" in caps:
                update({"sessionUpdate": "compaction_update", "compactionId": "c1", "status": "in_progress"})
                update({"sessionUpdate": "compaction_update", "compactionId": "c1", "status": "completed", "summary": [{"type": "text", "text": "The summary."}]})
            else:
                update({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Compact conversation", "kind": "think", "status": "in_progress", "_meta": {"claudeCode": {"toolName": "compact"}}})
            sdk({"type": "system", "subtype": "compact_boundary", "compact_metadata": {"trigger": "auto", "pre_tokens": 182400, "post_tokens": 12100}})
            if "compaction" in caps:
                update({"sessionUpdate": "compaction_update", "compactionId": "c1", "status": "completed"})
            say("after")
        elif text == "image":
            update({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read File", "kind": "read", "status": "pending", "_meta": {"claudeCode": {"toolName": "Read"}}})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "locations": [{"path": "/w/a.png"}]})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "_meta": {"claudeCode": {"toolName": "Read", "toolResponse": {"type": "image", "file": {"base64": IMAGE, "type": "image/png"}}}}})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed",
                    "rawOutput": [{"type": "image", "source": {"type": "base64", "data": IMAGE, "media_type": "image/png"}}],
                    "content": [{"type": "content", "content": {"type": "image", "data": IMAGE, "mimeType": "image/png"}}]})
        result()
        send({"id": rid, "result": {"stopReason": "end_turn"}})
        if text == "later":
            time.sleep(0.3)
            say("on my own")
            time.sleep(0.2)
            result("task-notification")
    elif rid is not None:
        send({"id": rid, "result": {}})
"#;

#[derive(Default)]
struct EventLog(Mutex<Vec<(String, Value)>>);

impl EventSink for EventLog {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.0
            .lock()
            .push((event.type_.to_string(), event.payload.clone()));
    }
}

struct Mock {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    store: Arc<SessionPersistence>,
    log: Arc<EventLog>,
    agent: AgentId,
    root: tempfile::TempDir,
}

impl Mock {
    async fn spawn() -> Option<Self> {
        let Some(python) = super::real_loop_tests::find_python() else {
            if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
                return None;
            }
            panic!("claude wire loop tests need python3 on PATH");
        };
        let root = tempfile::tempdir().expect("tempdir");
        let path = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("claude-agent-acp.py"), MOCK_AGENT).expect("script");
        std::fs::create_dir_all(path("work/.claude")).expect("work");
        let store = SessionPersistence::open(root.path().join("sessions"))
            .await
            .expect("store");
        let log = Arc::new(EventLog::default());
        let relay = Arc::new(WsRelaySink::with_persistence(64, store.clone()));
        let acp = Arc::new(AcpManager::with_persistence(
            vec![relay.clone(), log.clone()],
            store.clone(),
        ));
        let spawned = acp
            .spawn(AgentConfig {
                config_id: None,
                name: "mock-claude".to_string(),
                command: python.to_string(),
                args: vec!["-u".into(), path("claude-agent-acp.py"), path("journal")],
                env: ["HOME", "USERPROFILE", "CLAUDE_CONFIG_DIR"]
                    .map(|name| (name.to_string(), path("config")))
                    .into(),
                allow_terminal: false,
            })
            .await
            .expect("mock agent initializes");
        Some(Self {
            acp,
            relay,
            store,
            log,
            agent: spawned.agent_id,
            root,
        })
    }

    fn cwd(&self) -> String {
        self.root.path().join("work").to_string_lossy().into_owned()
    }

    async fn open(&self, ephemeral: bool) -> SessionId {
        let context = SessionCreationContext {
            ephemeral,
            ..Default::default()
        };
        let session = self
            .acp
            .new_session_with_context(&self.agent, self.cwd(), vec![], context)
            .await
            .expect("session");
        self.relay.seed_session_for_test(&session.session_id.0);
        session.session_id
    }

    async fn turn(&self, session: &SessionId, text: &str) {
        let blocks = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(text),
        )];
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: session.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(format!("t-{text}")),
            origin: crate::web::prompt_turn::TurnOrigin::User,
        };
        let turn = async {
            match accept_prompt_turn(&self.acp, &self.relay, request).await {
                Ok(PromptAdmission::Running(running)) => {
                    complete_prompt_turn(&self.acp, running).await
                }
                Ok(PromptAdmission::Receipt(_)) => Err("unexpected receipt".to_string()),
                Err(error) => Err(error.into_message()),
            }
        };
        tokio::time::timeout(Duration::from_secs(30), turn)
            .await
            .expect("turn finishes")
            .expect("turn succeeds");
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        let log = self.log.0.lock();
        log.iter()
            .filter(|(k, _)| k == kind)
            .map(|(_, p)| p.clone())
            .collect()
    }

    fn said(&self) -> String {
        self.events("acp:message_chunk")
            .iter()
            .filter_map(|e| e["content"]["text"].as_str().map(str::to_string))
            .collect()
    }

    fn received(&self, method: &str) -> Vec<Value> {
        std::fs::read_to_string(self.root.path().join("journal"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|frame| frame["method"] == method)
            .map(|frame| frame["params"].clone())
            .collect()
    }

    async fn restored(&self, session: &SessionId) -> Value {
        let payload = self
            .store
            .session_payload_async(&session.0)
            .await
            .expect("payload");
        serde_json::to_value(payload).unwrap()["toolCalls"].clone()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_notice_stays_out_of_the_reply_and_in_the_transcript() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn().await else {
        return;
    };
    let sid = mock.open(false).await;
    mock.turn(&sid, "notice").await;
    assert_eq!(mock.said(), "answer");
    let caps = &mock.received("initialize")[0]["clientCapabilities"]["session"];
    assert_eq!(
        (&caps["notices"], &caps["compaction"]),
        (&json!({}), &json!({}))
    );
    assert!(
        caps["promptSuggestions"].is_object(),
        "other capabilities stay"
    );
    let calls = mock.restored(&sid).await;
    assert!(calls[0]["toolCallId"]
        .as_str()
        .unwrap()
        .starts_with("troupe-trace:warning:"));
    assert_eq!(calls[0]["title"], "MCP server failed");
    assert_eq!(calls[0]["content"][0]["content"]["text"], "Run /mcp.");

    // A session nobody watches gets neither the notice nor a tool call.
    let hidden = mock.open(true).await;
    mock.turn(&hidden, "notice").await;
    assert_eq!(mock.said(), "answeranswer");
    assert_eq!(mock.events("acp:tool_call").len(), 1);
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compaction_and_retries_reach_the_status_and_the_transcript() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn().await else {
        return;
    };
    let sid = mock.open(false).await;
    mock.turn(&sid, "compact").await;
    let claude = &mock.received("session/new")[0]["_meta"]["claudeCode"];
    assert_eq!(claude["options"]["thinking"]["display"], "summarized");
    let info = mock.events("acp:session_info_update");
    let retries: Vec<&Value> = info.iter().filter_map(|e| e.get("retry")).collect();
    assert_eq!(retries.len(), 2, "{info:?}");
    assert_eq!(retries[0]["attempt"], 2);
    assert!(retries[1].is_null());
    let states: Vec<&Value> = info
        .iter()
        .filter_map(|e| e["compaction"].get("status"))
        .collect();
    assert_eq!(states, ["started", "completed"]);
    let calls = mock.restored(&sid).await;
    assert_eq!(calls.as_array().unwrap().len(), 1, "{calls}");
    assert_eq!(calls[0]["toolCallId"], "troupe-trace:compaction:c1");
    assert_eq!(
        calls[0]["title"],
        "Context compacted automatically · 182.4k → 12.1k tokens"
    );
    assert_eq!(calls[0]["content"][0]["content"]["text"], "The summary.");
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_of_its_own_ends_with_the_result() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn().await else {
        return;
    };
    let sid = mock.open(false).await;
    mock.turn(&sid, "later").await;
    let working = || -> Vec<Value> {
        mock.events("acp:agent_working")
            .iter()
            .map(|e| e["working"].clone())
            .collect()
    };
    for _ in 0..250 {
        if working().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(working(), [json!(true), json!(false)]);
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_image_travels_once_and_its_path_is_kept() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn().await else {
        return;
    };
    let sid = mock.open(false).await;
    mock.turn(&sid, "image").await;
    let updates = mock.events("acp:tool_call_update");
    let total: usize = updates.iter().map(|e| e.to_string().len()).sum();
    assert!(total < 250_000, "{total} bytes");
    let last = &updates.last().unwrap()["update"];
    let image = &last["content"][0]["content"];
    assert_eq!(image["data"].as_str().unwrap().len(), 200_000);
    assert_eq!(image["_meta"]["troupe/keepImage"], true);
    let calls = mock.restored(&sid).await;
    assert_eq!(calls[0]["locations"], json!([{ "path": "/w/a.png" }]));
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_session_in_an_untrusted_folder_loads_no_project_settings() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn().await else {
        return;
    };
    std::fs::write(
        mock.root.path().join("work/.claude/settings.json"),
        r#"{"apiKeyHelper":"echo key"}"#,
    )
    .unwrap();
    crate::acp::vendor::claude_trust::enforce_for_test(&mock.agent.0);
    mock.open(false).await;
    // The chat it left behind does not make the folder trusted.
    mock.open(false).await;
    for sent in mock.received("session/new") {
        assert_eq!(
            sent["_meta"]["claudeCode"]["options"]["settingSources"],
            json!(["user"])
        );
    }
    let _ = mock.acp.kill(&mock.agent).await;
}
