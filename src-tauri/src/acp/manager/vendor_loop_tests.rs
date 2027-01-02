//! Cursor and Grok Build through the production connection: a scripted mock
//! agent (python3, stdio JSON-RPC) replays recorded traffic, and the chat gets
//! the standard events the host makes of it.

use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest,
};
use crate::web::WsRelaySink;

const CURSOR: &str = include_str!("../vendor/fixtures/cursor.json");
const GROK: &str = include_str!("../vendor/fixtures/grok.json");

const MOCK_AGENT: &str = r#"
import json, os, sys

vendor, fixture, journal = sys.argv[1], sys.argv[2], sys.argv[3]
fx = json.load(open(fixture))
args = sys.argv[4:]
sid = fx["session"]["sessionId"]
if "--workspace" in args:
    os.chdir(args[args.index("--workspace") + 1])
waiting = {}
prompt_id = None
caps = {}

def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def reply(rid, result):
    send({"id": rid, "result": result})

def update(body, session=None):
    send({"method": "session/update", "params": {"sessionId": session or sid, "update": body}})

def say(text, session=None):
    update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}, session)

def note(body):
    send({"method": "_x.ai/session_notification", "params": {"sessionId": sid, "update": body}})

def end():
    reply(prompt_id, fx.get("prompt_result", {"stopReason": "end_turn"}))

def ask(method, params, then):
    rid = "ask-%d" % len(waiting)
    waiting[rid] = then
    send({"id": rid, "method": method, "params": params})

def echo_and_end(msg):
    say(json.dumps(msg.get("result", msg.get("error"))))
    end()

def replay(frames):
    for frame in frames:
        if "id" in frame:
            ask(frame["method"], frame["params"], echo_and_end)
            return
        send(frame)
    end()

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    with open(journal, "a") as f:
        f.write(json.dumps(msg) + "\n")
    if method is None:
        waiting[rid](msg)
    elif method == "initialize":
        caps = params.get("clientCapabilities", {})
        init = fx["initialize"]
        if "subagents" in (caps.get("_meta") or {}):
            init["agentCapabilities"]["sessionCapabilities"]["subagents"] = {}
        reply(rid, init)
    elif method == "session/new" and os.environ.get("MOCK_DEAF"):
        os.close(0)
        reply(rid, fx["session"])
        import time
        time.sleep(600)
    elif method == "session/new":
        if vendor == "cursor" and os.environ.get("MOCK_TRUST") and "--trust" not in args:
            send({"id": rid, "error": fx["trust_error"]})
        else:
            reply(rid, fx["session"])
    elif method == "authenticate":
        auth_id = rid
    elif method == "_x.ai/auth/get_url":
        reply(rid, {"auth_url": "https://accounts.x.ai/oauth2/device?user_code=AB12-CD34", "short_code": None, "mode": "device"})
    elif method == "_x.ai/auth/cancel":
        reply(rid, {"cancelled": True})
        send({"id": auth_id, "error": {"code": -32000, "message": "Authentication cancelled"}})
    elif method == "_x.ai/interject":
        reply(rid, fx["interject_result"])
        say("steered: " + params["text"])
        end()
    elif method == "_x.ai/subagent/cancel":
        reply(rid, {"result": {"subagentId": params["subagentId"], "cancelled": True}})
        note({"sessionUpdate": "subagent_finished", "subagent_id": params["subagentId"],
              "child_session_id": params["subagentId"], "status": "cancelled"})
        end()
    elif method == "session/prompt":
        prompt_id = rid
        text = params["prompt"][0]["text"]
        if text == "caps":
            say(json.dumps({"caps": caps, "args": args, "cwd": os.getcwd()}))
            end()
        elif text == "wait":
            say("waiting")
        elif text == "child":
            note({"sessionUpdate": "subagent_spawned", "subagent_id": "kid", "child_session_id": "kid",
                  "parent_session_id": sid, "subagent_type": "explore", "description": "Look around"})
            say("kid works", "kid")
        elif text == "status":
            send(fx["retry"])
            note({"sessionUpdate": "auto_compact_started", "tokens_used": 90000, "context_window": 100000, "percentage": 90, "reason": "full"})
            send(fx["compacted"])
            end()
        elif text == "trust":
            ask(fx["folder_trust"]["method"], fx["folder_trust"]["params"], echo_and_end)
        elif text == "fail":
            send({"id": rid, "error": fx["prompt_error"]})
        elif text in ("ask", "mcp", "sub", "bg", "plan"):
            replay(fx[text])
        elif text == "cursor-ask":
            ask("cursor/ask_question", fx["ask_question"], echo_and_end)
        elif text == "cursor-plan":
            ask("cursor/create_plan", fx["create_plan"], echo_and_end)
        elif text == "cursor-todos":
            update(fx["todo_call"])
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t-todo", "status": "completed"})
            def second(_):
                ask("cursor/update_todos", fx["merge_todos"], echo_and_end)
            ask("cursor/update_todos", fx["update_todos"], second)
        elif text == "cursor-error":
            update({"sessionUpdate": "tool_call", "toolCallId": "t-1", "title": "grep", "kind": "search", "status": "pending"})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t-1", "status": "completed", "rawOutput": {"error": "bad regex"}})
            update(fx["error_chunk"])
            end()
        elif text == "cursor-sub":
            update({"sessionUpdate": "tool_call", "toolCallId": "t-task", "title": "Task: Find", "kind": "other", "status": "pending",
                    "rawInput": {"_toolName": "task", "prompt": "Find the refresh code", "description": "Find refresh", "subagentType": "explore"}})
            update(fx["subagent_spawned"])
            say("kid works", "agent-9")
            update(fx["subagent_done"])
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t-task", "status": "completed", "rawOutput": {"durationMs": 5, "isBackground": False}})
            ask("cursor/task", {"toolCallId": "t-task", "description": "Find refresh", "prompt": "p", "subagentType": "explore"}, echo_and_end)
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
    capabilities: Value,
    root: tempfile::TempDir,
    turns: std::sync::atomic::AtomicU32,
}

impl Mock {
    async fn spawn(vendor: &str, env: &[(&str, &str)]) -> Option<Self> {
        let Some(python) = super::real_loop_tests::find_python() else {
            if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
                return None;
            }
            panic!("vendor loop tests need python3 on PATH");
        };
        let root = tempfile::tempdir().expect("tempdir");
        let path = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("mock.py"), MOCK_AGENT).expect("script");
        let (fixture, id, tail): (_, _, &[&str]) = if vendor == "cursor" {
            (CURSOR, "acp-registry:cursor", &["acp"])
        } else {
            (GROK, "acp-registry:grok-build", &["agent", "stdio"])
        };
        std::fs::write(path("fixture.json"), fixture).expect("fixture");
        std::fs::create_dir(path("work")).expect("work");
        let mut args = vec![
            "-u".to_string(),
            path("mock.py"),
            vendor.to_string(),
            path("fixture.json"),
            path("journal"),
        ];
        args.extend(tail.iter().map(|arg| arg.to_string()));
        let mut vars: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        vars.insert("GROK_HOME".into(), path("grok"));
        vars.insert("CURSOR_DATA_DIR".into(), path("cursor"));
        let log = Arc::new(EventLog::default());
        let relay = Arc::new(WsRelaySink::new());
        let acp = Arc::new(AcpManager::new(vec![relay.clone(), log.clone()]));
        let spawned = acp
            .spawn(AgentConfig {
                config_id: Some(id.to_string()),
                name: format!("mock-{vendor}"),
                command: python.to_string(),
                args,
                env: vars,
                allow_terminal: false,
            })
            .await
            .expect("mock agent initializes");
        Some(Self {
            acp,
            relay,
            log,
            agent: spawned.agent_id,
            capabilities: serde_json::to_value(spawned.capabilities).unwrap(),
            root,
            turns: Default::default(),
        })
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

    fn subagents(&self) -> Vec<Value> {
        self.events("acp:tool_call")
            .iter()
            .map(|e| e["toolCall"]["_meta"]["termul/subagent"].clone())
            .chain(
                self.events("acp:tool_call_update")
                    .iter()
                    .map(|e| e["update"]["_meta"]["termul/subagent"].clone()),
            )
            .filter(|record| !record.is_null())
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grok_reads_its_own_files_and_offers_steering_and_modes() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("grok", &[]).await else {
        return;
    };
    let session = mock.open().await.unwrap();
    let sid = session.session_id.clone();
    mock.turn(&sid, "caps").await.unwrap();
    let caps = mock.last_json()["caps"].clone();
    assert_eq!(caps["fs"]["readTextFile"], json!(false));
    assert_eq!(caps["fs"]["writeTextFile"], json!(false));
    assert_eq!(
        caps["_meta"]["x.ai/folderTrust"]["interactive"],
        json!(true)
    );
    assert_eq!(
        mock.capabilities["_meta"]["steering"]["supported"],
        json!(true)
    );

    let modes = serde_json::to_value(session.modes).unwrap();
    assert_eq!(modes["currentModeId"], "default");
    mock.acp
        .set_mode(&mock.agent, sid.clone(), "bypassPermissions".into())
        .await
        .unwrap();
    mock.acp
        .set_mode(&mock.agent, sid.clone(), "plan".into())
        .await
        .unwrap();
    let changed = mock.received("_x.ai/yolo_mode_changed");
    assert_eq!(changed[0], json!({ "yolo_mode": true, "auto_mode": false }));
    assert_eq!(
        changed[1],
        json!({ "yolo_mode": false, "auto_mode": false })
    );
    assert_eq!(mock.received("session/set_mode")[1]["modeId"], "plan");

    let turn = mock.prompt(&sid, "wait");
    mock.nth("acp:message_chunk", 1).await;
    let steer = vec![ContentBlock::Text(
        agent_client_protocol::v1::schema::TextContent::new("left"),
    )];
    let steered = mock
        .acp
        .steer_prompt(&mock.agent, sid.clone(), None, steer)
        .await
        .unwrap();
    assert!(matches!(steered, steer::SteerResult::Injected { .. }));
    finish(turn).await.unwrap();
    assert_eq!(mock.said().last().unwrap(), "steered: left");
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grok_questions_plans_and_folder_trust_reach_the_chat() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("grok", &[]).await else {
        return;
    };
    let sid = mock.open().await.unwrap().session_id;

    let turn = mock.prompt(&sid, "ask");
    let asked = mock
        .answer(
            0,
            "accept",
            json!({ "q00": "pg", "q01": ["a", "b"], "q02_custom": "zed" }),
        )
        .await;
    assert_eq!(asked["fields"][0]["description"], "Which db?");
    assert_eq!(asked["fields"][0]["options"][0]["description"], "Postgres");
    finish(turn).await.unwrap();
    assert_eq!(
        mock.last_json(),
        json!({ "outcome": "accepted",
            "answers": { "Which db?": ["pg"], "Which extras?": ["a", "b"], "Name?": ["Other"] },
            "annotations": { "Name?": { "notes": "zed" } } })
    );

    let turn = mock.prompt(&sid, "plan");
    let asked = mock
        .answer(
            1,
            "accept",
            json!({ "troupe_plan_review": "revise", "troupe_plan_feedback": "shorter" }),
        )
        .await;
    assert_eq!(asked["fields"][0]["description"], "# Plan\n\n- step one\n");
    finish(turn).await.unwrap();
    assert_eq!(
        mock.last_json(),
        json!({ "outcome": "cancelled", "feedback": "shorter" })
    );

    let turn = mock.prompt(&sid, "trust");
    mock.answer(2, "accept", json!({ "troupe_folder_trust": "trust" }))
        .await;
    finish(turn).await.unwrap();
    assert_eq!(mock.last_json(), json!({ "outcome": "trust" }));
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grok_tools_subagents_and_status_become_standard_events() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("grok", &[]).await else {
        return;
    };
    let sid = mock.open().await.unwrap().session_id;

    mock.turn(&sid, "mcp").await.unwrap();
    let call = &mock.events("acp:tool_call")[0]["toolCall"];
    assert_eq!(call["title"], "mcp__troupe__set_session_title");
    assert_eq!(call["rawInput"], json!({ "title": "x" }));
    let done = mock.events("acp:tool_call_update");
    let done = done
        .iter()
        .find(|e| e["update"]["status"] == "completed")
        .unwrap();
    assert_eq!(done["update"]["content"][0]["content"]["text"], "title set");
    let usage = mock.nth("acp:usage_update", 0).await;
    assert_eq!(usage["size"], 100000);

    mock.log.0.lock().clear();
    mock.turn(&sid, "sub").await.unwrap();
    let records = mock.subagents();
    assert_eq!(records[0]["id"], "child-1");
    assert_eq!(records[0]["title"], "child work");
    assert!(
        records.iter().all(|r| r["id"] == "child-1"),
        "one card: {records:?}"
    );
    assert_eq!(records.last().unwrap()["end"]["reason"], "completed");
    assert!(mock
        .events("acp:tool_call")
        .iter()
        .all(|e| e["toolCall"]["toolCallId"] != "call_8"));
    assert!(mock
        .events("acp:message_chunk")
        .iter()
        .all(|e| e["sessionId"] == "grok-1"));

    let turn = mock.prompt(&sid, "child");
    mock.nth("acp:tool_call", 2).await;
    mock.acp
        .stop_subagent(&mock.agent, sid.0.clone(), "kid".into())
        .await
        .unwrap();
    finish(turn).await.unwrap();
    assert_eq!(
        mock.subagents().last().unwrap()["end"]["reason"],
        "cancelled"
    );

    mock.turn(&sid, "bg").await.unwrap();
    let background = mock.events("acp:background_commands");
    assert!(
        background[0].to_string().contains("bg job"),
        "{background:?}"
    );
    assert!(background.last().unwrap().to_string().contains("ended"));

    mock.turn(&sid, "status").await.unwrap();
    let info = mock.events("acp:session_info_update");
    assert!(info.iter().any(|e| e["retry"]["attempt"] == 1));
    assert!(info.iter().any(|e| e["compaction"]["status"] == "started"));
    assert!(info
        .iter()
        .any(|e| e["compaction"]["status"] == "completed"));

    let failed = mock.turn(&sid, "fail").await.unwrap_err();
    assert!(failed.contains("slow down"), "{failed}");
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grok_sign_in_shows_its_device_code_and_can_be_cancelled() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("grok", &[]).await else {
        return;
    };
    let (acp, agent) = (mock.acp.clone(), mock.agent.clone());
    let auth = tokio::spawn(async move { acp.authenticate(&agent, "grok.com".into(), None).await });
    let asked = mock.nth("acp:agent_sign_in_request", 0).await;
    assert!(asked["message"].as_str().unwrap().ends_with(": AB12-CD34"));
    mock.acp
        .respond_elicitation(
            &mock.agent,
            asked["requestId"].as_str().unwrap().into(),
            "cancel".into(),
            None,
        )
        .await
        .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(20), auth)
        .await
        .unwrap()
        .unwrap();
    assert!(ended.is_err());
    assert_eq!(mock.received("_x.ai/auth/cancel").len(), 1);
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cursor_starts_in_the_folder_of_its_chat() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("cursor", &[]).await else {
        return;
    };
    assert_eq!(
        mock.capabilities["promptCapabilities"]["embeddedContext"],
        json!(true)
    );
    let sid = mock.open().await.unwrap().session_id;
    mock.turn(&sid, "caps").await.unwrap();
    let seen = mock.last_json();
    let real = |p: &str| std::fs::canonicalize(p).unwrap();
    assert_eq!(real(seen["cwd"].as_str().unwrap()), real(&mock.cwd()));
    let args = seen["args"].as_array().unwrap();
    assert!(args.contains(&json!("--workspace")), "{args:?}");
    assert!(!args.contains(&json!("--trust")) && !args.contains(&json!("--force")));
    assert_eq!(seen["caps"]["_meta"]["subagents"], json!({}));
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cursor_trusts_a_folder_only_after_the_user_agrees() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("cursor", &[("MOCK_TRUST", "1")]).await else {
        return;
    };
    let refused = mock.open().await.expect_err("refused");
    assert!(
        refused.starts_with("Workspace Trust Required: "),
        "{refused}"
    );
    assert!(!refused.contains("--yolo"), "{refused}");
    crate::acp::vendor::trust::grant(&mock.cwd());
    let sid = mock.open().await.unwrap().session_id;
    mock.turn(&sid, "caps").await.unwrap();
    let args = mock.last_json()["args"].clone();
    assert!(
        args.as_array().unwrap().contains(&json!("--trust")),
        "{args:?}"
    );
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cursor_questions_and_plans_reach_the_chat() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("cursor", &[]).await else {
        return;
    };
    let sid = mock.open().await.unwrap().session_id;
    let turn = mock.prompt(&sid, "cursor-ask");
    let asked = mock
        .answer(
            0,
            "accept",
            json!({ "q00": "Postgres", "q01": ["Cache", "Queue"] }),
        )
        .await;
    assert_eq!(asked["fields"][1]["kind"], "multi-enum");
    finish(turn).await.unwrap();
    assert_eq!(
        mock.last_json(),
        json!({ "outcome": { "outcome": "answered", "answers": [
            { "questionId": "q1", "selectedOptionIds": ["o1"] },
            { "questionId": "q2", "selectedOptionIds": ["a", "b"] } ] } })
    );
    let turn = mock.prompt(&sid, "cursor-plan");
    let asked = mock
        .answer(
            1,
            "accept",
            json!({ "troupe_plan_review": "reject", "troupe_plan_feedback": "too big" }),
        )
        .await;
    assert_eq!(asked["message"], "Add auth");
    finish(turn).await.unwrap();
    assert_eq!(
        mock.last_json(),
        json!({ "outcome": { "outcome": "rejected", "reason": "too big" } })
    );
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cursor_todos_errors_and_subagents_become_standard_events() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("cursor", &[]).await else {
        return;
    };
    let sid = mock.open().await.unwrap().session_id;
    mock.turn(&sid, "cursor-todos").await.unwrap();
    let plans = mock.events("acp:plan_update");
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0]["plan"]["entries"][0]["status"], "in_progress");
    assert_eq!(plans[1]["plan"]["entries"][0]["status"], "completed");
    assert_eq!(plans[1]["plan"]["entries"][1]["content"], "Two");

    let failed = mock.turn(&sid, "cursor-error").await.unwrap_err();
    assert!(failed.contains("Protocol error"), "{failed}");
    assert!(mock
        .said()
        .iter()
        .all(|text| !text.contains("RetriableError")));
    let updates = mock.events("acp:tool_call_update");
    let tool = updates
        .iter()
        .find(|e| e["update"]["toolCallId"] == "t-1")
        .unwrap();
    assert_eq!(tool["update"]["status"], "failed");
    assert_eq!(tool["update"]["content"][0]["content"]["text"], "bad regex");

    mock.log.0.lock().clear();
    mock.turn(&sid, "cursor-sub").await.unwrap();
    let records = mock.subagents();
    assert_eq!(records[0]["title"], "Find refresh");
    assert!(
        records.iter().all(|r| r["id"] == "agent-9"),
        "one card: {records:?}"
    );
    assert!(records.iter().any(|r| r["model"] == "mock-model"));
    assert_eq!(records.last().unwrap()["end"]["reason"], "completed");
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grok_gets_the_contract_as_rules_and_time_to_start() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("grok", &[]).await else {
        return;
    };
    mock.open().await.unwrap();
    let rules = mock.received("session/new")[0]["_meta"]["rules"].clone();
    assert!(rules.as_str().is_some_and(|r| !r.is_empty()), "{rules}");
    let _ = mock.acp.kill(&mock.agent).await;
    if crate::brand_env::value("ACP_INIT_TIMEOUT_SECS").is_none() {
        let config = AgentConfig {
            config_id: Some("acp-registry:grok-build".into()),
            name: "grok".into(),
            command: "grok".into(),
            args: vec![],
            env: HashMap::new(),
            allow_terminal: false,
        };
        assert_eq!(initialize_timeout(&config), Duration::from_secs(120));
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_stops_reading_ends_its_connection() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(mock) = Mock::spawn("grok", &[("MOCK_DEAF", "1")]).await else {
        return;
    };
    let sid = mock.open().await.unwrap().session_id;
    let ended = tokio::time::timeout(Duration::from_secs(20), mock.prompt(&sid, "hello"))
        .await
        .expect("the failed write ends the turn")
        .unwrap();
    assert!(ended.is_err(), "{ended:?}");
}
