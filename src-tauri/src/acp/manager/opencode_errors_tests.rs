//! OpenCode errors and token use through the production connection: a mock
//! agent (python3) answers as OpenCode 2.7.0 does.

use std::time::Duration;

use super::*;
use crate::web::WsRelaySink;
use crate::web::prompt_turn::{
    PromptAdmission, PromptTurnRequest, accept_prompt_turn, complete_prompt_turn,
};

const MOCK_AGENT: &str = r#"
import json, sys

ERRORS = {
    "case-auth": {"code": -32000, "message": "Authentication required: provider authentication required", "data": {}},
    "case-quota": {"code": -32003, "message": "Pay up", "data": {"service": "session", "errorName": "provider.quota", "status": 403, "retryAfterMs": 3600000}},
    "case-budget": {"code": -32603, "message": "Internal error: Switch models to keep going.", "data": {"service": "session", "errorName": "provider.model-budget-limit", "status": 400}},
    "case-command": {"code": -32603, "message": "Internal error: No paused goal to resume.", "data": {"service": "command", "errorName": "CommandExecutionError"}},
}

def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method == "initialize":
        send({"id": rid, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": True},
              "authMethods": [{"id": "opencode-login", "name": "Login with opencode", "type": "terminal", "args": ["--login"]}],
              "agentInfo": {"name": "OpenCode", "version": "2.7.0"}}})
    elif method == "session/new":
        send({"id": rid, "result": {"sessionId": "ses_mock"}})
    elif method == "session/prompt":
        text = json.dumps(params["prompt"])
        error = next((e for k, e in ERRORS.items() if k in text), None)
        if error:
            send({"id": rid, "error": error})
        else:
            send({"method": "session/update", "params": {"sessionId": "ses_mock", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}}}})
            send({"id": rid, "result": {"stopReason": "end_turn", "usage": {"inputTokens": 400, "outputTokens": 60, "thoughtTokens": 40, "cachedReadTokens": 600, "totalTokens": 1100}}})
    elif rid is not None:
        send({"id": rid, "result": {}})
"#;

#[derive(Default)]
struct EventLog(Mutex<Vec<(String, Value)>>);

impl EventSink for EventLog {
    fn emit(&self, event: &AcpEvent) {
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
    session: SessionId,
    _root: tempfile::TempDir,
}

impl Mock {
    async fn spawn(config_id: &str) -> Option<Self> {
        let Some(python) = super::super::real_loop_tests::find_python() else {
            if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
                return None;
            }
            panic!("opencode loop tests need python3 on PATH");
        };
        let root = tempfile::tempdir().expect("tempdir");
        let path = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("mock.py"), MOCK_AGENT).expect("script");
        std::fs::create_dir_all(path("work")).expect("work");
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
                config_id: Some(config_id.to_string()),
                name: "mock-opencode".to_string(),
                command: python.to_string(),
                args: vec!["-u".into(), path("mock.py")],
                env: ["HOME", "USERPROFILE", "XDG_CONFIG_HOME", "XDG_DATA_HOME"]
                    .map(|name| (name.to_string(), path("home")))
                    .into(),
                allow_terminal: false,
            })
            .await
            .expect("mock agent initializes");
        let session = acp
            .new_session(&spawned.agent_id, path("work"), vec![])
            .await
            .expect("session")
            .session_id;
        relay.seed_session_for_test(&session.0);
        Some(Self {
            acp,
            relay,
            store,
            log,
            agent: spawned.agent_id,
            session,
            _root: root,
        })
    }

    /// The reply of a turn and its terminator.
    async fn turn(&self, text: &str) -> (Result<StopReason, String>, Value) {
        let blocks = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(text),
        )];
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: self.session.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(uuid::Uuid::new_v4().to_string()),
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
        let reply = tokio::time::timeout(Duration::from_secs(30), turn)
            .await
            .expect("turn finishes");
        let log = self.log.0.lock();
        let end = log
            .iter()
            .rev()
            .find(|(kind, _)| kind == events::EVENT_PROMPT_COMPLETE);
        (reply, end.expect("terminator").1.clone())
    }

    async fn restored(&self) -> Value {
        let payload = self
            .store
            .session_payload_async(&self.session.0)
            .await
            .expect("payload");
        serde_json::to_value(payload).unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_turns_carry_their_verdict() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::spawn("acp-registry:opencode").await else {
        return;
    };

    let (reply, end) = mock.turn("case-auth").await;
    assert!(reply.unwrap_err().starts_with("ACP_AUTH_REQUIRED: "));
    assert_eq!(end["error"]["code"], -32000);
    assert_eq!(end["error"]["opencode"]["kind"], "sign-in");

    let (reply, end) = mock.turn("case-budget").await;
    assert_eq!(
        reply.unwrap_err(),
        "ACP_PROVIDER_QUOTA_EXCEEDED: Switch models to keep going."
    );
    assert_eq!(
        end["error"]["opencode"]["name"],
        "provider.model-budget-limit"
    );

    let (reply, end) = mock.turn("case-command").await;
    assert_eq!(reply.unwrap_err(), "No paused goal to resume.");
    assert_eq!(end["error"]["message"], "No paused goal to resume.");
    assert_eq!(end["error"]["opencode"]["kind"], "command");

    let before = crate::acp::session_persistence::now_millis();
    let (reply, end) = mock.turn("case-quota").await;
    assert_eq!(reply.unwrap_err(), "ACP_PROVIDER_QUOTA_EXCEEDED: Pay up");
    assert_eq!(end["error"]["providerCode"], "provider_quota_exceeded");
    let resets = end["error"]["opencode"]["resetsAt"].as_u64().unwrap();
    assert!((before + 3_600_000..before + 3_660_000).contains(&resets));
    let restored = mock.restored().await;
    assert_eq!(
        restored["metadata"]["lastTurnError"]["opencode"],
        end["error"]["opencode"]
    );
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_reports_its_tokens() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::spawn("acp-registry:opencode").await else {
        return;
    };
    let (reply, end) = mock.turn("case-ok").await;
    assert_eq!(reply, Ok(StopReason::EndTurn));
    let usage =
        json!({ "input": 400, "output": 60, "reasoning": 40, "cacheRead": 600, "total": 1100 });
    assert_eq!(end["usage"], usage);
    let restored = mock.restored().await;
    assert_eq!(restored["messages"][1]["turnUsage"], usage);
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn other_agents_keep_their_turn_end() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::spawn("custom-mock").await else {
        return;
    };
    let (_, end) = mock.turn("case-ok").await;
    assert!(end.get("usage").is_none());
    let (reply, end) = mock.turn("case-auth").await;
    assert_eq!(
        reply.unwrap_err(),
        "Authentication required: provider authentication required"
    );
    assert!(end["error"].get("opencode").is_none());
    let _ = mock.acp.kill(&mock.agent).await;
}

/// Against a real OpenCode with a scripted model. `OPENCODE_REAL` is the
/// binary, `OPENCODE_REAL_CWD` a folder, and `OPENCODE_REAL_PROMPTS` a file
/// with one prompt per line. Prints what each turn gave.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn real_opencode_turns() {
    let var = |name: &str| std::env::var(name).expect(name);
    let root = tempfile::tempdir().unwrap();
    let store = SessionPersistence::open(root.path().join("sessions"))
        .await
        .unwrap();
    let log = Arc::new(EventLog::default());
    let relay = Arc::new(WsRelaySink::with_persistence(64, store.clone()));
    let acp = Arc::new(AcpManager::with_persistence(
        vec![relay.clone(), log.clone()],
        store.clone(),
    ));
    let spawned = acp
        .spawn(AgentConfig {
            config_id: Some("acp-registry:opencode".into()),
            name: "OpenCode".into(),
            command: var("OPENCODE_REAL"),
            args: vec!["acp".into()],
            env: Default::default(),
            allow_terminal: false,
        })
        .await
        .unwrap();
    let session = acp
        .new_session(&spawned.agent_id, var("OPENCODE_REAL_CWD"), vec![])
        .await
        .unwrap()
        .session_id;
    relay.seed_session_for_test(&session.0);
    let mock = Mock {
        acp,
        relay,
        store,
        log,
        agent: spawned.agent_id,
        session,
        _root: root,
    };
    tokio::time::sleep(Duration::from_secs(1)).await;
    for prompt in std::fs::read_to_string(var("OPENCODE_REAL_PROMPTS"))
        .unwrap()
        .lines()
    {
        let (reply, end) = mock.turn(prompt).await;
        println!(
            "REAL reply={reply:?} error={} usage={}",
            end["error"], end["usage"]
        );
    }
    let restored = mock.restored().await;
    println!(
        "REAL restored lastTurnError={}",
        restored["metadata"]["lastTurnError"]
    );
    for message in restored["messages"].as_array().unwrap() {
        if !message["turnUsage"].is_null() {
            println!("REAL restored turnUsage={}", message["turnUsage"]);
        }
    }
    let _ = mock.acp.kill(&mock.agent).await;
}
