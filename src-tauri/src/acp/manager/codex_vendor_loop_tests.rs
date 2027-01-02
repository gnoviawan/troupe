//! Codex through the production connection: a scripted mock agent (python3,
//! stdio JSON-RPC) speaks as codex-acp 2.18 does, and the chat gets what the
//! vendor adapter makes of it.

use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest,
};
use crate::web::WsRelaySink;

const MOCK_AGENT: &str = r#"
import json, os, sys

sid = "codex-1"
server = "none"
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

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method is None and rid == 0:
        update({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
                "rawOutput": {"result": {"content": [{"type": "text", "text": "planned"}],
                                         "structuredContent": None, "_meta": None}, "error": None}})
        end()
    elif method is None and rid == 1:
        say(json.dumps(msg["result"]))
        end()
    elif method == "initialize":
        reply(rid, {"protocolVersion": 1, "agentCapabilities": {"loadSession": True},
                    "_meta": {"steering": {"supported": True}}})
    elif method == "session/new":
        server = params["mcpServers"][0]["name"]
        reply(rid, {"sessionId": sid})
        update({"sessionUpdate": "available_commands_update",
                "availableCommands": [{"name": "$imagegen", "description": "Draw", "input": None}]})
    elif method == "_session/steering":
        text = params["prompt"][0]["text"]
        if params.get("_meta", {}).get("steering", {}).get("idleBehavior") != "promptRequired":
            reply(rid, {"outcome": "unexpected"})
        elif text == "fail":
            reply(rid, {"outcome": "failed"})
        elif text == "idle":
            reply(rid, {"outcome": "promptRequired", "reason": "noRunningTurn"})
        else:
            reply(rid, {"outcome": "startedNewTurn"})
            end()
    elif method == "session/prompt":
        prompt_id = rid
        text = params["prompt"][0]["text"]
        if text == "env":
            say(json.dumps({"config": json.loads(os.environ["CODEX_CONFIG"]), "server": server}))
            end()
        elif text == "mcp":
            send({"method": "quota/status_update", "params": {"pools": []}})
            update({"sessionUpdate": "tool_call", "toolCallId": "c1", "kind": "execute",
                    "title": server + ": read_chat", "status": "in_progress",
                    "rawInput": {"server": server, "tool": "read_chat", "arguments": {"id": "7"}},
                    "_meta": {"is_mcp_tool_call": True}})
            send({"id": 0, "method": "session/request_permission", "params": {"sessionId": sid,
                  "toolCall": {"toolCallId": "c1", "kind": "execute", "status": "pending"},
                  "_meta": {"is_mcp_tool_approval": True},
                  "options": [{"optionId": "allow_once", "name": "Allow", "kind": "allow_once"},
                              {"optionId": "cancel", "name": "Cancel", "kind": "reject_once"}]}})
        elif text == "ask":
            send({"id": 1, "method": "elicitation/create", "params": {"sessionId": sid,
                  "toolCallId": "c2", "mode": "form", "message": "Codex needs your input to continue.",
                  "_meta": {"codex": {"autoResolutionMs": None}},
                  "requestedSchema": {"type": "object", "required": ["env"], "properties": {
                      "env": {"title": "Which environment?", "description": "Env", "type": "string",
                              "_meta": {"codex": {"isOther": True, "isSecret": False}},
                              "oneOf": [{"const": "Prod", "title": "Prod", "description": "live"},
                                        {"const": "None of the above", "title": "None of the above",
                                         "description": "Provide a different answer in the note field."}]},
                      "env_note": {"type": "string", "title": "Additional answer or note",
                                   "_meta": {"codex": {"questionId": "env", "role": "user_note",
                                                       "isSecret": False}}}}}}})
        elif text == "wait":
            say("waiting")
        else:
            say("echo: " + text)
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
    session: SessionId,
    _root: tempfile::TempDir,
    turns: std::sync::atomic::AtomicU32,
}

fn blocks(text: &str) -> Vec<ContentBlock> {
    vec![ContentBlock::Text(
        agent_client_protocol::v1::schema::TextContent::new(text),
    )]
}

impl Mock {
    async fn spawn(config_toml: &str) -> Option<Self> {
        let Some(python) = super::real_loop_tests::find_python() else {
            if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
                return None;
            }
            panic!("codex loop tests need python3 on PATH");
        };
        let root = tempfile::tempdir().expect("tempdir");
        let path = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("mock.py"), MOCK_AGENT).expect("script");
        std::fs::create_dir(path("work")).expect("work");
        std::fs::create_dir(path("home")).expect("home");
        std::fs::write(path("home/config.toml"), config_toml).expect("config");
        let log = Arc::new(EventLog::default());
        let relay = Arc::new(WsRelaySink::new());
        let acp = Arc::new(AcpManager::new(vec![relay.clone(), log.clone()]));
        let spawned = acp
            .spawn(AgentConfig {
                config_id: Some("acp-registry:codex-acp".to_string()),
                name: "mock-codex".to_string(),
                command: python.to_string(),
                args: vec!["-u".to_string(), path("mock.py")],
                env: HashMap::from([
                    ("CODEX_HOME".to_string(), path("home")),
                    ("CODEX_CONFIG".to_string(), r#"{"model":"m"}"#.to_string()),
                    ("DISABLE_MCP_CONFIG_FILTERING".to_string(), "false".into()),
                ]),
                allow_terminal: false,
            })
            .await
            .expect("mock agent initializes");
        let session = acp
            .new_session(&spawned.agent_id, path("work"), vec![])
            .await
            .expect("session opens")
            .session_id;
        relay.seed_session_for_test(&session.0);
        Some(Self {
            acp,
            relay,
            log,
            agent: spawned.agent_id,
            session,
            _root: root,
            turns: Default::default(),
        })
    }

    fn prompt(&self, text: &str) -> tokio::task::JoinHandle<Result<StopReason, String>> {
        let n = self.turns.fetch_add(1, Ordering::SeqCst);
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: self.session.clone(),
            content: blocks(text),
            record_content: blocks(text),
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

    async fn nth(&self, kind: &str, n: usize) -> Value {
        for _ in 0..500 {
            let found = self
                .log
                .0
                .lock()
                .iter()
                .filter(|(k, _)| k == kind)
                .nth(n)
                .map(|(_, payload)| payload.clone());
            if let Some(event) = found {
                return event;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no {kind} event: {:?}", self.log.0.lock());
    }

    async fn said(&self, n: usize) -> String {
        let event = self.nth("acp:message_chunk", n).await;
        event["content"]["text"].as_str().unwrap().to_string()
    }

    async fn steer(&self, text: &str) -> Result<steer::SteerResult, String> {
        self.acp
            .steer_prompt(&self.agent, self.session.clone(), None, blocks(text))
            .await
    }
}

async fn finish(turn: tokio::task::JoinHandle<Result<StopReason, String>>) {
    tokio::time::timeout(Duration::from_secs(30), turn)
        .await
        .expect("turn finishes")
        .expect("turn task")
        .expect("turn ends");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_mcp_calls_reach_the_chat_under_the_hosts_name() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("[mcp_servers.troupe]\ncommand = \"troupe\"\n").await else {
        return;
    };
    finish(mock.prompt("env")).await;
    let env: Value = serde_json::from_str(&mock.said(0).await).unwrap();
    assert_eq!(
        env,
        json!({ "config": { "model": "m", "thread_unload_delay_secs": 0 }, "server": "troupe_host" })
    );

    let turn = mock.prompt("mcp");
    let asked = mock.nth("acp:permission_request", 0).await;
    let call = &asked["toolCall"];
    assert_eq!(call["title"], "troupe: read_chat");
    assert_eq!(call["kind"], "other");
    assert_eq!(call["rawInput"]["server"], "troupe");
    assert_eq!(
        call["content"][0]["content"]["text"],
        "{\n  \"id\": \"7\"\n}"
    );
    mock.acp
        .respond_permission(
            &mock.agent,
            asked["requestId"].as_str().unwrap().to_string(),
            Some("allow_once".into()),
        )
        .await
        .unwrap();
    finish(turn).await;
    let started = mock.nth("acp:tool_call", 0).await;
    assert_eq!(started["toolCall"]["title"], "troupe: read_chat");
    // The schema leaves the default kind `other` out.
    assert!(matches!(
        started["toolCall"]["kind"].as_str(),
        None | Some("other")
    ));
    let done = mock.nth("acp:tool_call_update", 0).await;
    assert_eq!(done["update"]["content"][0]["content"]["text"], "planned");
    assert!(done["update"]["rawOutput"]["result"].is_object());
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_questions_skills_and_steers_cross_the_adapter() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("").await else {
        return;
    };
    let commands = mock.nth("acp:commands_update", 0).await;
    assert_eq!(commands["availableCommands"][0]["name"], "skill:imagegen");
    finish(mock.prompt("/skill:imagegen a cat")).await;
    assert_eq!(mock.said(0).await, "echo: $imagegen a cat");

    let turn = mock.prompt("ask");
    let asked = mock.nth("acp:elicitation_request", 0).await;
    assert_eq!(asked["fields"][0]["description"], "Which environment?");
    assert_eq!(asked["fields"][0]["options"].as_array().unwrap().len(), 1);
    assert_eq!(asked["fields"][1]["name"], "env_custom");
    mock.acp
        .respond_elicitation(
            &mock.agent,
            asked["requestId"].as_str().unwrap().to_string(),
            "accept".into(),
            json!({ "env_custom": "mine" }).as_object().cloned(),
        )
        .await
        .unwrap();
    finish(turn).await;
    let answer: Value = serde_json::from_str(&mock.said(1).await).unwrap();
    assert_eq!(
        answer["content"],
        json!({ "env": "None of the above", "env_note": "mine" })
    );

    let turn = mock.prompt("wait");
    mock.said(2).await;
    let failed = mock.steer("fail").await.unwrap_err();
    assert!(
        failed.contains("Codex could not add this message"),
        "{failed}"
    );
    assert!(matches!(
        mock.steer("idle").await.unwrap(),
        steer::SteerResult::PromptRequired { .. }
    ));
    assert!(matches!(
        mock.steer("old").await.unwrap(),
        steer::SteerResult::Injected { .. }
    ));
    finish(turn).await;
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_gets_a_limit_for_ask_user_calls() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("").await else {
        return;
    };
    let server = &mock.acp.host_plan_server;
    assert_eq!(
        server.ask_limit_for_tests(&mock.agent.0),
        Some(Duration::from_secs(240))
    );
    mock.acp.kill(&mock.agent).await.unwrap();
    assert_eq!(server.ask_limit_for_tests(&mock.agent.0), None);
}
