//! OpenCode status through the production connection: a scripted agent
//! answers as `opencode acp` 2.7.0 does.

use std::time::Duration;

use super::*;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest,
};
use crate::web::WsRelaySink;

const MOCK_AGENT: &str = r#"
import json, sys

def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def update(body):
    send({"method": "session/update", "params": {"sessionId": sid, "update": body}})

def say(mid, text):
    update({"sessionUpdate": "agent_message_chunk", "messageId": mid, "content": {"type": "text", "text": text}})

def goal(value):
    update({"sessionUpdate": "session_info_update", "_meta": {"opencode/goal": value}})

GOAL = {"id": "g1", "objective": "Ship it", "status": "active", "rounds": 1, "maxRounds": 50, "boot": "b", "updatedAt": 1}
compactions = 0
for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method == "initialize":
        standard = "compaction" in params.get("clientCapabilities", {}).get("session", {})
        send({"id": rid, "result": {"protocolVersion": 1, "authMethods": [],
              "agentCapabilities": {"loadSession": True, "sessionCapabilities": {"resume": {}, "close": {}}},
              "agentInfo": {"name": "OpenCode", "version": "2.7.0"}}})
    elif method == "session/new":
        send({"id": rid, "result": {"sessionId": "ses_1"}})
    elif method == "session/prompt":
        sid = params["sessionId"]
        text = params["prompt"][0]["text"]
        if text == "work":
            update({"sessionUpdate": "session_info_update", "title": "Agent title"})
            update({"sessionUpdate": "session_info_update", "_meta": {"opencode/retry": {"attempt": 2}}})
            update({"sessionUpdate": "session_info_update", "_meta": {"opencode/retry": None}})
            say("m1", "Part one.")
            say("m2", "Part ")
            say("m2", "two.")
            update({"sessionUpdate": "usage_update", "used": 70000, "size": 100000, "cost": {"amount": 0.5, "currency": "USD"}})
        elif text == "/compact":
            compactions += 1
            cid = "c%d" % compactions
            if standard:
                update({"sessionUpdate": "compaction_update", "compactionId": cid, "status": "in_progress"})
                if compactions == 1:
                    update({"sessionUpdate": "compaction_update", "compactionId": cid, "status": "completed", "summary": [{"type": "text", "text": "The summary"}]})
                else:
                    update({"sessionUpdate": "compaction_update", "compactionId": cid, "status": "failed", "summary": None, "error": "Nothing to compact yet"})
            else:
                update({"sessionUpdate": "session_info_update", "_meta": {"opencode/compaction": {"status": "started", "messageId": cid, "reason": "manual"}}})
                update({"sessionUpdate": "session_info_update", "_meta": {"opencode/compaction": {"status": "failed", "messageId": cid, "reason": "manual", "error": {"message": "Nothing to compact yet"}}}})
        elif text == "goal":
            goal(GOAL)
        elif text == "clear":
            goal(None)
        send({"id": rid, "result": {"stopReason": "end_turn"}})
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
    config: AgentConfig,
    agent: AgentId,
    root: tempfile::TempDir,
    turns: std::sync::atomic::AtomicU32,
}

impl Mock {
    async fn spawn() -> Option<Self> {
        let Some(python) = super::super::real_loop_tests::find_python() else {
            if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
                return None;
            }
            panic!("opencode status tests need python3 on PATH");
        };
        let root = tempfile::tempdir().expect("tempdir");
        let path = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("agent.py"), MOCK_AGENT).expect("script");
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
        let config = AgentConfig {
            config_id: Some("acp-registry:opencode".into()),
            name: "OpenCode".into(),
            command: python.to_string(),
            args: vec!["-u".into(), path("agent.py")],
            env: ["HOME", "USERPROFILE"]
                .map(|name| (name.to_string(), path("home")))
                .into(),
            allow_terminal: false,
        };
        let agent = acp.spawn(config.clone()).await.expect("agent").agent_id;
        Some(Self {
            acp,
            relay,
            store,
            log,
            config,
            agent,
            root,
            turns: Default::default(),
        })
    }

    fn cwd(&self) -> String {
        self.root.path().join("work").to_string_lossy().into_owned()
    }

    async fn open(&self) -> SessionId {
        let session = self
            .acp
            .new_session_with_context(&self.agent, self.cwd(), vec![], Default::default())
            .await
            .expect("session");
        self.relay.seed_session_for_test(&session.session_id.0);
        session.session_id
    }

    /// Go on in a new agent process.
    async fn restart(&mut self, session: &SessionId) {
        let _ = self.acp.kill(&self.agent).await;
        self.agent = self
            .acp
            .spawn(self.config.clone())
            .await
            .expect("agent")
            .agent_id;
        self.acp
            .resume_session(&self.agent, session.clone(), self.cwd(), vec![], None)
            .await
            .expect("resume");
    }

    async fn turn(&self, session: &SessionId, text: &str) {
        let n = self.turns.fetch_add(1, Ordering::SeqCst);
        let blocks = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(text),
        )];
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: session.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(format!("t{n}")),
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

    fn goals(&self) -> Vec<Value> {
        self.events("acp:session_info_update")
            .iter()
            .filter_map(|e| e.get("goal").cloned())
            .collect()
    }

    async fn payload(&self, session: &SessionId) -> Value {
        let payload = self
            .store
            .session_payload_async(&session.0)
            .await
            .expect("payload");
        serde_json::to_value(payload).unwrap()
    }
}

async fn worked() -> Option<(Mock, SessionId)> {
    let mock = Mock::spawn().await?;
    let sid = mock.open().await;
    mock.turn(&sid, "work").await;
    Some((mock, sid))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_compaction_stays_in_the_transcript() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some((mock, sid)) = worked().await else {
        return;
    };
    mock.turn(&sid, "/compact").await;
    mock.turn(&sid, "/compact").await;
    let payload = mock.payload(&sid).await;
    let last = payload["toolCalls"].as_array().unwrap().last().cloned();
    let last = last.unwrap_or(Value::Null);
    assert_eq!(last["title"], "Compaction failed · Nothing to compact yet");
    assert_eq!(last["status"], "failed");
    assert_eq!(payload["metadata"]["title"], "Agent title");
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compaction_leaves_a_divider_and_stale_usage() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some((mock, sid)) = worked().await else {
        return;
    };
    mock.turn(&sid, "/compact").await;
    let payload = mock.payload(&sid).await;
    let calls = &payload["toolCalls"];
    assert_eq!(calls[0]["toolCallId"], "troupe-trace:compaction:c1");
    assert_eq!(calls[0]["content"][0]["content"]["text"], "The summary");
    assert_eq!(payload["usage"]["stale"], true);
    assert_eq!(payload["usage"]["cost"]["amount"], 0.5);
    let usage = mock.events("acp:usage_update");
    assert_eq!(usage.len(), 2, "{usage:?}");
    assert_eq!(usage[1]["stale"], true);
    assert_eq!(usage[1]["used"], 70000);
    let states: Vec<Value> = mock
        .events("acp:session_info_update")
        .iter()
        .filter_map(|e| e["compaction"].get("status").cloned())
        .collect();
    assert_eq!(states, ["started", "completed"]);

    mock.turn(&sid, "work").await;
    assert!(mock.payload(&sid).await["usage"].get("stale").is_none());
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usage_is_marked_as_reported_per_turn() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some((mock, sid)) = worked().await else {
        return;
    };
    let usage = &mock.events("acp:usage_update")[0];
    assert_eq!(usage["perTurn"], true);
    assert!(usage.get("stale").is_none());
    assert_eq!(mock.payload(&sid).await["usage"]["perTurn"], true);
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn separate_replies_stay_separate_in_history() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some((mock, sid)) = worked().await else {
        return;
    };
    let payload = mock.payload(&sid).await;
    let replies: Vec<(&Value, &Value)> = payload["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "agent")
        .map(|m| (&m["blocks"][0]["text"], &m["messageId"]))
        .collect();
    assert_eq!(
        replies,
        [
            (&json!("Part one."), &json!("m1")),
            (&json!("Part two."), &json!("m2"))
        ]
    );
    assert_eq!(mock.store.metadata(&sid.0).unwrap().message_count, 3);
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_passes_a_protected_title_and_survives_a_reopen() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mut mock) = Mock::spawn().await else {
        return;
    };
    let sid = mock.open().await;
    mock.turn(&sid, "work").await;
    let sinks: Vec<Arc<dyn EventSink>> = vec![mock.relay.clone()];
    super::super::history::record_local_title(
        &mock.store,
        &sinks,
        mock.agent.clone(),
        sid.0.clone(),
        "Kept title".into(),
    )
    .await
    .unwrap();

    mock.turn(&sid, "goal").await;
    let goal = json!({ "id": "g1", "objective": "Ship it", "status": "active",
        "rounds": 1, "maxRounds": 50 });
    assert_eq!(mock.goals(), std::slice::from_ref(&goal));
    let payload = mock.payload(&sid).await;
    assert_eq!(payload["goal"], goal);
    assert_eq!(payload["metadata"]["title"], "Kept title");

    mock.restart(&sid).await;
    let payload = mock.payload(&sid).await;
    assert_eq!(payload["goal"]["status"], "paused");
    assert_eq!(payload["goal"]["reason"], RESTARTED);

    mock.turn(&sid, "clear").await;
    assert_eq!(mock.goals().last(), Some(&Value::Null));
    assert!(mock.payload(&sid).await.get("goal").is_none());
    let _ = mock.acp.kill(&mock.agent).await;
}

/// A model for the real binary. It prints its port.
const MOCK_MODEL: &str = r###"
import json, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

judged = 0
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        self.send_response(200); self.end_headers(); self.wfile.write(b'{"data":[]}')
    def do_POST(self):
        global judged
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        last = json.dumps(body["messages"][-1]["content"])
        text = "Working on it."
        if "You MUST use this format" in last:
            text = "## Objective\n- Ship the release"
        elif "reviewer for the session" in last:
            judged += 1
            if "HOLD" in last:
                time.sleep(60)
            text = json.dumps({"verdict": "continue" if judged == 1 else "done", "reason": "Checked %d" % judged})
        elif not body.get("tools"):
            text = "Mock title"
        def chunk(delta, finish=None, **extra):
            c = {"id": "c", "object": "chat.completion.chunk", "created": 1, "model": "m1",
                 "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
            c.update(extra)
            return "data: " + json.dumps(c) + "\n\n"
        out = chunk({"role": "assistant", "content": ""}) + chunk({"content": text}) + chunk({}, "stop")
        out += chunk({}, usage={"prompt_tokens": 5000, "completion_tokens": 100, "total_tokens": 5100})
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        self.wfile.write((out + "data: [DONE]\n\n").encode())

s = ThreadingHTTPServer(("127.0.0.1", 0), H)
print(s.server_address[1], flush=True)
s.serve_forever()
"###;

impl Mock {
    async fn goal_becomes(&self, status: Option<&str>) -> Value {
        for _ in 0..300 {
            if let Some(goal) = self.goals().last() {
                if goal["status"].as_str() == status {
                    return goal.clone();
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("goal never became {status:?}: {:?}", self.goals());
    }
}

/// `TROUPE_OPENCODE_BIN=/path/to/opencode cargo test --lib real_opencode_status -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a real OpenCode 2 binary in TROUPE_OPENCODE_BIN"]
async fn real_opencode_status() {
    use std::io::BufRead;
    let binary = std::env::var("TROUPE_OPENCODE_BIN").expect("TROUPE_OPENCODE_BIN");
    let mut mock = Mock::spawn().await.expect("python3");
    let _ = mock.acp.kill(&mock.agent).await;
    let mut model = std::process::Command::new(&mock.config.command)
        .args(["-c", MOCK_MODEL])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut port = String::new();
    std::io::BufReader::new(model.stdout.take().unwrap())
        .read_line(&mut port)
        .unwrap();
    let home = mock.root.path().join("home");
    let config_dir = home.join(".config/opencode");
    std::fs::create_dir_all(&config_dir).unwrap();
    let config = json!({
        "model": "mock/m1",
        "providers": { "mock": { "name": "Mock", "env": ["MOCK_KEY"],
            "package": "@opencode/ai/providers/openai-compatible",
            "settings": { "baseURL": format!("http://127.0.0.1:{}/v1", port.trim()) },
            "models": { "m1": { "name": "M1",
                "capabilities": { "tools": true, "input": ["text"], "output": ["text"] },
                "limit": { "context": 100000, "output": 8000 } } } } }
    });
    std::fs::write(config_dir.join("opencode.json"), config.to_string()).unwrap();
    for (name, dir) in [
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_DATA_HOME", ".local/share"),
        ("XDG_STATE_HOME", ".local/state"),
        ("XDG_CACHE_HOME", ".cache"),
    ] {
        let dir = home.join(dir).to_string_lossy().into_owned();
        mock.config.env.insert(name.into(), dir);
    }
    mock.config.env.insert("MOCK_KEY".into(), "k".into());
    mock.config.env.insert("DO_NOT_TRACK".into(), "1".into());
    mock.config.command = binary;
    mock.config.args = vec!["acp".into()];
    mock.agent = mock.acp.spawn(mock.config.clone()).await.unwrap().agent_id;

    let sid = mock.open().await;
    mock.turn(&sid, "/compact").await;
    mock.turn(&sid, "Remember the release").await;
    let title = mock.payload(&sid).await["metadata"]["title"].clone();
    mock.turn(&sid, "/compact").await;
    let payload = mock.payload(&sid).await;
    println!("title {title} -> {}", payload["metadata"]["title"]);
    println!("usage {}", payload["usage"]);
    println!("calls {}", payload["toolCalls"]);
    assert_eq!(payload["metadata"]["title"], title);
    assert_eq!(payload["usage"]["stale"], true);
    assert_eq!(payload["toolCalls"][0]["status"], "failed");
    assert_eq!(payload["toolCalls"][1]["title"], "Context compacted");
    assert!(payload["toolCalls"][1]["content"]
        .to_string()
        .contains("Ship the release"));

    mock.turn(&sid, "/goal Ship the release").await;
    mock.goal_becomes(Some("complete")).await;
    let payload = mock.payload(&sid).await;
    let ids: Vec<&Value> = payload["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["messageId"])
        .collect();
    println!("goals {:?}", mock.goals());
    println!("message ids {ids:?}");
    assert_eq!(payload["goal"]["rounds"], 1);
    assert_eq!(ids.iter().filter(|id| id.is_string()).count(), 3);

    mock.turn(&sid, "/goal HOLD this").await;
    mock.goal_becomes(Some("active")).await;
    mock.turn(&sid, "/goal pause").await;
    mock.goal_becomes(Some("paused")).await;
    mock.turn(&sid, "/goal resume").await;
    mock.goal_becomes(Some("active")).await;
    mock.restart(&sid).await;
    let goal = mock.payload(&sid).await["goal"].clone();
    println!("after restart {goal}");
    assert_eq!(goal["status"], "paused");
    mock.turn(&sid, "/goal resume").await;
    mock.goal_becomes(Some("active")).await;
    mock.turn(&sid, "/goal clear").await;
    mock.goal_becomes(None).await;
    assert!(mock.payload(&sid).await.get("goal").is_none());

    let _ = mock.acp.kill(&mock.agent).await;
    let _ = model.kill();
    let _ = model.wait();
}
