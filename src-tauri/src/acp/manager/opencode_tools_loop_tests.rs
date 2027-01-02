//! OpenCode's tools and questions through the production connection. The mock
//! agent keeps the newest `troupe` server, as OpenCode does, and calls the
//! host the way the MCP child does.

use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest,
};
use crate::web::WsRelaySink;

const MOCK_AGENT: &str = r#"
import json, socket, sys

journal = sys.argv[1]
count = 0
server = {}
sid = None
prompt_id = None

def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def reply(rid, result):
    send({"id": rid, "result": result})

def update(body):
    send({"method": "session/update", "params": {"sessionId": sid, "update": body}})

def say(text):
    update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})

def end():
    reply(prompt_id, {"stopReason": "end_turn"})

def plan():
    caller = server["TERMUL_PLAN_SESSION_ID"]
    if caller.startswith("opencode:"):
        caller += "/" + sid
    frame = {"token": server["TERMUL_PLAN_TOKEN"], "session_id": caller, "kind": "plan", "todos": [{"content": sid}]}
    with socket.create_connection(("127.0.0.1", int(server["TERMUL_PLAN_PORT"]))) as s:
        s.sendall((json.dumps(frame) + "\n").encode())
        return json.loads(s.makefile().readline())

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    with open(journal, "a") as f:
        f.write(json.dumps(msg) + "\n")
    if method is None:
        say(json.dumps(msg.get("result", msg.get("error"))))
        end()
    elif method == "initialize":
        reply(rid, {"protocolVersion": 1, "agentInfo": {"name": "OpenCode", "version": "2.7.0"},
                    "agentCapabilities": {"loadSession": True, "sessionCapabilities": {"close": {}, "resume": {}}}})
    elif method == "session/new":
        count += 1
        for s in params.get("mcpServers", []):
            if s["name"] == "troupe":
                server = {e["name"]: e["value"] for e in s["env"]}
        reply(rid, {"sessionId": "ses_%d" % count})
    elif method == "session/prompt":
        prompt_id, sid = rid, params["sessionId"]
        text = " ".join(b.get("text", "") for b in params["prompt"])
        if "do-plan" in text:
            say(json.dumps(plan()))
            end()
        elif "do-tools" in text:
            update({"sessionUpdate": "tool_call", "toolCallId": "c1", "name": "shell", "title": "exit 3", "kind": "execute",
                    "status": "in_progress", "rawInput": {"command": "exit 3"}})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
                    "content": [{"type": "content", "content": {"type": "text", "text": "Exit code: 3"}}],
                    "rawOutput": {"metadata": {"status": "completed", "exit": 3}}})
            image = {"type": "content", "content": {"type": "image", "mimeType": "image/png", "data": "A" * 100000}}
            update({"sessionUpdate": "tool_call", "toolCallId": "c2", "name": "read", "title": "read", "kind": "read", "status": "pending"})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "c2", "status": "completed", "content": [image]})
            end()
        elif "do-ask" in text:
            send({"id": "p1", "method": "session/request_permission", "params": {"sessionId": sid,
                  "toolCall": {"toolCallId": "c3", "name": "read", "title": ".env", "kind": "read", "status": "pending", "rawInput": {"path": ".env"}},
                  "options": [{"optionId": "once", "kind": "allow_once", "name": "Allow once"},
                              {"optionId": "always", "kind": "allow_always", "name": "Always allow"},
                              {"optionId": "reject", "kind": "reject_once", "name": "Reject"}]}})
        elif "do-form" in text:
            props = {}
            for i in range(12):
                props["q%d" % i] = {"type": "string", "title": "H%d" % i, "description": "Q?", "oneOf": [{"const": "a", "title": "Alpha"}]}
            send({"id": "f1", "method": "elicitation/create", "params": {"mode": "form", "sessionId": sid, "message": "Questions",
                  "requestedSchema": {"type": "object", "properties": props, "required": []}}})
        else:
            say("echo")
            end()
    elif rid is not None:
        reply(rid, {})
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
    log: Arc<EventLog>,
    agent: AgentId,
    root: tempfile::TempDir,
    turns: std::sync::atomic::AtomicU32,
}

impl Mock {
    async fn spawn() -> Option<Self> {
        let Some(python) = super::real_loop_tests::find_python() else {
            if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
                return None;
            }
            panic!("loop tests need python3 on PATH");
        };
        let root = tempfile::tempdir().expect("tempdir");
        let path = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("mock.py"), MOCK_AGENT).expect("script");
        std::fs::create_dir(path("work")).expect("work");
        let env = [("HOME", path("")), ("USERPROFILE", path("")), ("XDG_CONFIG_HOME", path("config")), ("XDG_DATA_HOME", path("data"))]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        let log = Arc::new(EventLog::default());
        let relay = Arc::new(WsRelaySink::new());
        let acp = Arc::new(AcpManager::new(vec![relay.clone(), log.clone()]));
        let spawned = acp
            .spawn(AgentConfig {
                config_id: Some("acp-registry:opencode".to_string()),
                name: "OpenCode".to_string(),
                command: python.to_string(),
                args: vec!["-u".into(), path("mock.py"), path("journal"), "acp".into()],
                env,
                allow_terminal: false,
            })
            .await
            .expect("mock agent initializes");
        Some(Self { acp, relay, log, agent: spawned.agent_id, root, turns: Default::default() })
    }

    fn cwd(&self) -> String {
        self.root.path().join("work").to_string_lossy().into_owned()
    }

    async fn open(&self) -> Result<NewSessionOutcome, String> {
        let session = self
            .acp
            .new_session(&self.agent, self.cwd(), vec![])
            .await?;
        self.relay.seed_session_for_test(&session.session_id.0);
        Ok(session)
    }

    fn prompt(
        &self,
        session: &SessionId,
        text: &str,
    ) -> tokio::task::JoinHandle<Result<StopReason, String>> {
        let blocks = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(text),
        )];
        let n = self.turns.fetch_add(1, Ordering::SeqCst);
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: session.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(format!("t{n}")),
            origin: crate::web::prompt_turn::TurnOrigin::User,
        };
        let (acp, relay) = (self.acp.clone(), self.relay.clone());
        tokio::spawn(async move {
            match accept_prompt_turn(&acp, &relay, request).await {
                Ok(PromptAdmission::Running(running)) => complete_prompt_turn(&acp, running).await,
                Ok(PromptAdmission::Receipt(_)) => Err("unexpected receipt".to_string()),
                Err(error) => Err(error.into_message()),
            }
        })
    }

    async fn turn(&self, session: &SessionId, text: &str) -> Result<StopReason, String> {
        finish(self.prompt(session, text)).await
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        let log = self.log.0.lock();
        log.iter()
            .filter(|(k, _)| k == kind)
            .map(|(_, payload)| payload.clone())
            .collect()
    }

    async fn nth(&self, kind: &str, n: usize) -> Value {
        for _ in 0..250 {
            if let Some(event) = self.events(kind).get(n) {
                return event.clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no {kind} event; the agent said {:?}", self.said());
    }

    fn said(&self) -> Vec<String> {
        self.events("acp:message_chunk")
            .iter()
            .filter_map(|e| e["content"]["text"].as_str().map(str::to_string))
            .collect()
    }

    fn last_json(&self) -> Value {
        serde_json::from_str(self.said().last().expect("a reply")).expect("json reply")
    }

    async fn answer(&self, n: usize, action: &str, content: Value) -> Value {
        let asked = self.nth("acp:elicitation_request", n).await;
        self.acp
            .respond_elicitation(
                &self.agent,
                asked["requestId"].as_str().unwrap().to_string(),
                action.to_string(),
                content.as_object().cloned(),
            )
            .await
            .expect("answered");
        asked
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

}

async fn finish(
    turn: tokio::task::JoinHandle<Result<StopReason, String>>,
) -> Result<StopReason, String> {
    tokio::time::timeout(Duration::from_secs(30), turn)
        .await
        .expect("turn finishes")
        .expect("turn task")
}

const META: &str = crate::acp::vendor::opencode::TOOL_META;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_chats_in_one_process_keep_their_own_tools() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn().await else { return };
    let a = mock.open().await.unwrap().session_id;
    let b = mock.open().await.unwrap().session_id;
    mock.turn(&a, "do-plan").await.unwrap();
    assert_eq!(mock.last_json()["ok"], true);
    assert_eq!(mock.nth("acp:plan_update", 0).await["sessionId"], a.0.as_str());
    mock.acp.close_session(&mock.agent, b).await.unwrap();
    mock.turn(&a, "do-plan").await.unwrap();
    assert_eq!(mock.last_json()["ok"], true);
    let opened = mock.received("session/new");
    assert_eq!(opened[0]["mcpServers"], opened[1]["mcpServers"]);
    let prompt = mock.received("session/prompt")[0].to_string();
    assert!(prompt.contains("tools.troupe.set_session_title"), "{prompt}");
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tool_details_and_questions_reach_the_chat() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn().await else { return };
    let sid = mock.open().await.unwrap().session_id;
    mock.turn(&sid, "do-tools").await.unwrap();
    let shell = mock.nth("acp:tool_call_update", 0).await["update"].clone();
    assert_eq!(shell["status"], "failed");
    assert_eq!(shell["_meta"][META], json!({ "name": "shell", "exit": 3 }));
    let read = mock.nth("acp:tool_call_update", 1).await["update"].clone();
    assert_eq!(read["content"][0]["content"]["_meta"]["troupe/keepImage"], true);

    let turn = mock.prompt(&sid, "do-ask");
    let asked = mock.nth("acp:permission_request", 0).await;
    assert_eq!(asked["toolCall"]["_meta"][META]["verb"], "read");
    assert_eq!(asked["toolCall"]["_meta"][META]["stops"], true);
    let id = asked["requestId"].as_str().unwrap().to_string();
    mock.acp.respond_permission(&mock.agent, id, Some("once".into())).await.unwrap();
    finish(turn).await.unwrap();

    let turn = mock.prompt(&sid, "do-form");
    let asked = mock.answer(0, "accept", json!({ "troupe_oc_q011": "a" })).await;
    finish(turn).await.unwrap();
    assert_eq!(asked["fields"][2]["title"], "H2");
    assert_eq!(asked["fields"][0]["options"][0]["label"], "Alpha");
    assert_eq!(mock.last_json()["content"], json!({ "q11": "a" }));
    let _ = mock.acp.kill(&mock.agent).await;
}
