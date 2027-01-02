//! OpenCode children and turns through the production connection, against a
//! scripted mock agent that speaks as OpenCode 2.7.0 does.

use std::time::Duration;

use serde_json::{json, Value};

use crate::acp::manager::*;

const MOCK: &str = r#"
import json, os, subprocess, sys, threading, time
journal = sys.argv[1]
lock = threading.Lock()
busy = False
sid = "ses_root"

def send(o):
    o["jsonrpc"] = "2.0"
    with lock:
        sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
def reply(i, r): send({"id": i, "result": r})
def update(u): send({"method": "session/update", "params": {"sessionId": sid, "update": u}})
def say(t, m="m1"): update({"sessionUpdate": "agent_message_chunk", "messageId": m, "content": {"type": "text", "text": t}})
def kid(**b):
    b.update(rootSessionId=sid, childSessionId="ses_kid", parentSessionId=sid, depth=1, title="Look around")
    send({"method": "opencode/session/child_update", "params": b})
def end(i): reply(i, {"stopReason": "end_turn", "_meta": {}})
def later(f): threading.Thread(target=f, daemon=True).start()
def launch():
    update({"sessionUpdate": "tool_call", "toolCallId": "c1", "name": "subagent", "title": "subagent", "kind": "think", "status": "pending", "rawInput": {}})
    update({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "in_progress", "kind": "think", "title": "subagent",
            "rawInput": {"agent": "explore", "description": "Look around", "prompt": "Find it"}})
    kid(type="status", status="created")
    update({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "The subagent is working in the background"}}],
            "rawOutput": {"metadata": {"sessionID": "ses_kid", "status": "running"}}})
    kid(type="status", status="running")
    kid(type="update", update={"sessionUpdate": "agent_message_chunk", "messageId": "k1", "content": {"type": "text", "text": "kid text"}})
def wake():
    global busy
    busy = True
    say("follow-up", "m2")
    busy = False
def finish_kid():
    time.sleep(0.3); kid(type="status", status="completed"); wake()
def work():
    global busy
    time.sleep(0.2); say("reviewed"); time.sleep(0.2); busy = False
def shell():
    p = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(1)"])
    update({"sessionUpdate": "tool_call", "toolCallId": "s1", "name": "shell", "title": "sleep 1", "kind": "execute", "status": "in_progress", "rawInput": {"command": "sleep 1"}})
    update({"sessionUpdate": "tool_call_update", "toolCallId": "s1", "status": "completed", "rawOutput": {"metadata": {"shellID": "sh_1", "status": "running", "pid": p.pid}}})
    def wait():
        p.wait(); wake()
    later(wait)
def hang():
    time.sleep(0.2)
    update({"sessionUpdate": "tool_call", "toolCallId": "t1", "name": "shell", "title": "sleep 99", "kind": "execute", "status": "in_progress"})

for line in sys.stdin:
    msg = json.loads(line)
    with open(journal, "a") as f: f.write(line)
    m, i, p = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if m is None:
        if i == "ask":
            ok = msg.get("result", {}).get("outcome", {}).get("outcome") == "selected"
            kid(type="status", status="completed" if ok else "interrupted")
            later(wake)
    elif m == "initialize":
        reply(i, {"protocolVersion": 1, "agentInfo": {"name": "OpenCode", "version": "2.7.0"}, "_meta": {"steering": {"supported": True}},
                  "agentCapabilities": {"loadSession": True, "sessionCapabilities": {"close": {}, "resume": {}}, "_meta": {"opencode/child-session-updates": True}}})
    elif m == "session/new":
        reply(i, {"sessionId": sid})
        update({"sessionUpdate": "available_commands_update", "availableCommands": [{"name": "review", "description": ""}, {"name": "goal", "description": ""}, {"name": "compact", "description": ""}]})
    elif m == "_session/steering":
        if busy: send({"id": i, "error": {"code": -32602, "message": "Invalid params: image content has no data or uri"}})
        else: reply(i, {"outcome": "promptRequired", "reason": "noRunningTurn"})
    elif m == "session/close":
        if p["sessionId"] == sid: busy = False
        else: kid(type="status", status="interrupted")
        reply(i, {})
    elif m == "session/prompt":
        text = p["prompt"][0].get("text", "")
        if text.startswith("/goal"):
            busy = True; end(i); later(work)
        elif text.startswith("/review hang"):
            busy = True; end(i); later(hang)
        elif text.startswith("/review"):
            busy = True; end(i); later(work)
        elif text == "ask":
            launch()
            send({"id": "ask", "method": "session/request_permission", "params": {"sessionId": sid,
                  "toolCall": {"toolCallId": "ses_kid:x", "title": "echo", "kind": "execute", "status": "pending",
                               "_meta": {"opencode/child-session": {"id": "ses_kid", "parentID": sid, "depth": 1}}},
                  "options": [{"optionId": "once", "name": "Allow once", "kind": "allow_once"}]}})
            say("launched"); end(i)
        elif text == "kid":
            launch(); say("launched"); end(i); later(finish_kid)
        elif text == "hold":
            launch(); say("launched"); end(i)
        elif text == "shell":
            shell(); say("started"); end(i)
        else:
            say("echo"); end(i)
    elif i is not None:
        reply(i, {})
"#;

#[derive(Default)]
struct Log(Mutex<Vec<(String, Value)>>);

impl EventSink for Log {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.0
            .lock()
            .push((event.type_.to_string(), event.payload.clone()));
    }
}

struct Mock {
    acp: Arc<AcpManager>,
    log: Arc<Log>,
    agent: AgentId,
    sid: SessionId,
    dir: tempfile::TempDir,
}

impl Mock {
    async fn start(sessions: SubagentSessions) -> Option<Self> {
        let python = crate::acp::manager::real_loop_tests::find_python()?;
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("mock.py"), MOCK).unwrap();
        std::fs::create_dir(path("work")).unwrap();
        let log = Arc::new(Log::default());
        let acp = Arc::new(AcpManager::new(vec![log.clone()]));
        let config = AgentConfig {
            config_id: Some("acp-registry:opencode".into()),
            name: "mock-opencode".into(),
            command: python.to_string(),
            args: vec!["-u".into(), path("mock.py"), path("journal"), "acp".into()],
            env: HashMap::from([
                ("HOME".to_string(), path("")),
                ("XDG_CONFIG_HOME".to_string(), path(".config")),
            ]),
            allow_terminal: false,
        };
        let agent = acp
            .spawn_with_sinks(config, false, vec![log.clone()], None, sessions)
            .await
            .unwrap()
            .agent_id;
        let sid = acp
            .new_session(&agent, path("work"), vec![])
            .await
            .unwrap()
            .session_id;
        let mock = Self {
            acp,
            log,
            agent,
            sid,
            dir,
        };
        mock.until("commands", |m| !m.events("acp:commands_update").is_empty())
            .await;
        Some(mock)
    }

    async fn turn(&self, words: &str) -> StopReason {
        let content = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(words),
        )];
        let started = self
            .acp
            .start_prompt(&self.agent, self.sid.clone(), content, None, None)
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(20), self.acp.wait_prompt(started))
            .await
            .expect("turn ends")
            .unwrap()
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        self.log
            .0
            .lock()
            .iter()
            .filter(|(k, _)| k == kind)
            .map(|(_, v)| v.clone())
            .collect()
    }

    async fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..500 {
            if done(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no {what}: {:?}", self.log.0.lock());
    }

    fn said(&self) -> Vec<String> {
        self.events("acp:message_chunk")
            .iter()
            .filter(|e| e["parentToolCallId"].is_null())
            .filter_map(|e| e["content"]["text"].as_str().map(str::to_string))
            .collect()
    }

    fn calls(&self) -> Vec<Value> {
        self.log
            .0
            .lock()
            .iter()
            .filter_map(|(k, e)| match k.as_str() {
                "acp:tool_call" => Some(e["toolCall"].clone()),
                "acp:tool_call_update" => Some(e["update"].clone()),
                _ => None,
            })
            .collect()
    }

    fn record(&self) -> Value {
        self.calls()
            .iter()
            .rev()
            .map(|c| c["_meta"]["termul/subagent"].clone())
            .find(|r| !r.is_null())
            .unwrap_or_default()
    }

    fn working(&self) -> Vec<bool> {
        self.events("acp:agent_working")
            .iter()
            .filter_map(|e| e["working"].as_bool())
            .collect()
    }

    fn received(&self, method: &str) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("journal"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|f| f["method"] == method)
            .map(|f| f["params"].clone())
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_child_request_outlives_the_turn() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::start(SubagentSessions::Advertise).await else {
        return;
    };
    assert_eq!(mock.turn("ask").await, StopReason::EndTurn);
    mock.until("request", |m| {
        !m.events("acp:permission_request").is_empty()
    })
    .await;
    let asked = mock.events("acp:permission_request").remove(0);
    assert_eq!(asked["subagentId"], "ses_kid");
    assert_eq!(asked["sessionId"], "ses_root");
    let record = mock.record();
    assert_eq!(record["role"], "explore");
    assert_eq!(record["prompt"], "Find it");
    assert_eq!(record["activity"], "requires_action");
    assert_eq!(record["caps"]["usage"], false);
    assert!(
        mock.calls().iter().all(|c| c["toolCallId"] != "c1"),
        "one card only"
    );
    assert_eq!(mock.said(), ["launched"]);

    let id = asked["requestId"].as_str().unwrap().to_string();
    mock.acp
        .respond_permission(&mock.agent, id, Some("once".into()))
        .await
        .unwrap();
    mock.until("end", |m| m.record()["end"]["reason"] == "completed")
        .await;
    mock.until("idle", |m| m.working() == [true, false]).await;
    assert_eq!(mock.said(), ["launched", "follow-up"]);
    assert!(mock.calls().iter().any(|c| c["toolCallId"]
        .as_str()
        .unwrap_or("")
        .starts_with("troupe-trace:info:followup-")));
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_child_can_be_stopped() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::start(SubagentSessions::Advertise).await else {
        return;
    };
    mock.turn("hold").await;
    assert_eq!(mock.record()["activity"], "running");
    mock.acp
        .stop_subagent(&mock.agent, mock.sid.0.clone(), "ses_kid".into())
        .await
        .unwrap();
    mock.until("stop", |m| m.record()["end"]["reason"] == "cancelled")
        .await;
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn command_turns_hold_and_stop() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::start(SubagentSessions::Advertise).await else {
        return;
    };
    assert_eq!(mock.turn("/review").await, StopReason::EndTurn);
    assert_eq!(mock.said(), ["reviewed"]);
    assert!(mock.working().is_empty());

    let stop = async {
        mock.until("call", |m| {
            m.calls().iter().any(|c| c["toolCallId"] == "t1")
        })
        .await;
        mock.acp
            .cancel_prompt(&mock.agent, mock.sid.clone())
            .await
            .unwrap();
    };
    let (reason, ()) = tokio::join!(mock.turn("/review hang"), stop);
    assert_eq!(reason, StopReason::Cancelled);
    assert!(mock
        .calls()
        .iter()
        .any(|c| c["toolCallId"] == "t1" && c["status"] == "failed"));
    assert_eq!(mock.received("session/resume")[0]["sessionId"], "ses_root");
    assert_eq!(mock.turn("again").await, StopReason::EndTurn);
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_background_shell_is_listed_until_it_ends() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::start(SubagentSessions::Advertise).await else {
        return;
    };
    mock.turn("shell").await;
    let state = |m: &Mock| {
        m.events("acp:background_commands")
            .last()
            .map(|e| e["commands"][0]["state"].clone())
    };
    assert_eq!(state(&mock), Some(json!("running")));
    mock.until("shell end", |m| state(m) == Some(json!("ended")))
        .await;
    let _ = mock.acp.kill(&mock.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_orchestrated_run_waits_for_the_follow_up() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::start(SubagentSessions::Orchestrated).await else {
        return;
    };
    assert_eq!(mock.turn("kid").await, StopReason::EndTurn);
    assert_eq!(mock.said().concat(), "launched\n\nfollow-up");
    let _ = mock.acp.kill(&mock.agent).await;
}

/// Against a real `opencode acp` whose model follows `@@base64(steps)@@`
/// scripts. `TROUPE_LIVE_OPENCODE` names the binary and `TROUPE_LIVE_CWD` a
/// project; the environment holds the OpenCode config.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a real OpenCode and a scripted model"]
async fn live_opencode() {
    use base64::Engine;
    let script = |steps: Value| {
        format!(
            "@@{}@@",
            base64::engine::general_purpose::STANDARD.encode(steps.to_string())
        )
    };
    let live = |sessions| async move {
        let log = Arc::new(Log::default());
        let acp = Arc::new(AcpManager::new(vec![log.clone()]));
        let ask =
            json!({ "permissions": [{ "action": "edit", "resource": "*", "effect": "ask" }] });
        let config = AgentConfig {
            config_id: Some("acp-registry:opencode".into()),
            name: "OpenCode".into(),
            command: std::env::var("TROUPE_LIVE_OPENCODE").unwrap(),
            args: vec!["acp".into()],
            env: HashMap::from([("OPENCODE_CONFIG_CONTENT".to_string(), ask.to_string())]),
            allow_terminal: false,
        };
        let spawned = acp
            .spawn_with_sinks(config, false, vec![log.clone()], None, sessions)
            .await
            .unwrap();
        let version = serde_json::to_value(&spawned.capabilities).unwrap()["_meta"]
            ["troupe/opencode"]["version"]
            .as_str()
            .unwrap()
            .to_string();
        let cwd = std::env::var("TROUPE_LIVE_CWD").unwrap();
        let sid = acp
            .new_session(&spawned.agent_id, cwd, vec![])
            .await
            .unwrap()
            .session_id;
        let mock = Mock {
            acp,
            log,
            agent: spawned.agent_id,
            sid,
            dir: tempfile::tempdir().unwrap(),
        };
        mock.until("commands", |m| !m.events("acp:commands_update").is_empty())
            .await;
        (mock, version)
    };
    let launch = |steps: Value| {
        script(json!([
        { "tool": "subagent", "args": { "agent": "general", "description": "Look around", "prompt": script(steps) } },
        { "delay": 300, "text": "launched" } ]))
    };
    let (m, version) = live(SubagentSessions::Advertise).await;
    let forwards = !version.starts_with("2.6");
    println!("OpenCode {version}");

    m.turn(&launch(json!([{ "delay": 1500, "text": "kid done" }])))
        .await;
    println!("child at turn end: {}", m.record());
    assert_eq!(m.record()["activity"], "running");
    assert_eq!(m.record()["role"], "general");
    m.until("child end", |m| m.record()["end"]["reason"] == "completed")
        .await;
    m.until("follow-up end", |m| m.working() == [true, false])
        .await;
    println!("said: {:?}", m.said());
    assert!(!m.said().concat().contains("kid done"));

    let file = format!("live-{}.txt", std::process::id());
    m.turn(&launch(json!([{ "delay": 1200, "tool": "write", "args": { "path": file, "content": "x" } }, { "text": "wrote" }]))).await;
    m.until("request", |m| {
        !m.events("acp:permission_request").is_empty()
    })
    .await;
    let asked = m.events("acp:permission_request").remove(0);
    assert!(asked["subagentId"].is_string(), "{asked}");
    if forwards {
        m.turn(&script(json!([{ "text": "between" }]))).await;
        let id = asked["requestId"].as_str().unwrap().to_string();
        m.acp
            .respond_permission(&m.agent, id, Some("once".into()))
            .await
            .unwrap();
        m.until("second child end", |m| {
            m.record()["end"]["reason"] == "completed"
        })
        .await;
        println!("child request survived the next turn");
    } else {
        let id = asked["requestId"].as_str().unwrap().to_string();
        m.acp
            .respond_permission(&m.agent, id, Some("once".into()))
            .await
            .unwrap();
        m.until("second child end", |m| {
            m.record()["end"]["reason"] == "completed"
        })
        .await;
    }
    m.until("idle", |m| m.working().last() == Some(&false))
        .await;

    m.turn(&launch(json!([{ "delay": 60000, "text": "never" }])))
        .await;
    let id = m.record()["id"].as_str().unwrap().to_string();
    tokio::time::sleep(Duration::from_millis(500)).await;
    m.acp
        .stop_subagent(&m.agent, m.sid.0.clone(), id)
        .await
        .unwrap();
    m.until("child stop", |m| m.record()["end"]["reason"] == "cancelled")
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    m.until("idle", |m| m.working().last() == Some(&false))
        .await;
    println!("one child stopped");

    m.turn(&script(json!([{ "tool": "shell", "args": { "command": "sleep 2", "background": true } }, { "text": "bg" }]))).await;
    let state = |m: &Mock| {
        m.events("acp:background_commands")
            .last()
            .map(|e| e["commands"][0]["state"].clone())
    };
    assert_eq!(state(&m), Some(json!("running")));
    m.until("shell end", |m| state(m) == Some(json!("ended")))
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    m.until("idle", |m| m.working().last() == Some(&false))
        .await;
    println!("shell tracked to its end");

    let began = std::time::Instant::now();
    assert_eq!(
        m.turn(&format!(
            "/review {}",
            script(json!([{ "delay": 1500, "text": "reviewed" }]))
        ))
        .await,
        StopReason::EndTurn
    );
    println!("/review took {:?}", began.elapsed());
    assert!(began.elapsed() >= Duration::from_millis(1400));
    assert_eq!(m.said().concat().contains("reviewed"), forwards);

    let notices = |m: &Mock| {
        m.calls()
            .iter()
            .filter(|c| {
                c["toolCallId"]
                    .as_str()
                    .unwrap_or("")
                    .starts_with("troupe-trace:warning")
            })
            .count()
    };
    let began = std::time::Instant::now();
    m.turn(&format!("/review {}", script(json!([{ "err": 401 }]))))
        .await;
    println!(
        "failing /review took {:?}, notices {}",
        began.elapsed(),
        notices(&m)
    );
    assert_eq!(notices(&m), usize::from(forwards));

    let mark = std::env::temp_dir().join(format!("live-stop-{}", std::process::id()));
    let words = format!(
        "/review {}",
        script(json!([{ "text": "stopping soon", "tool": "shell",
        "args": { "command": format!("sleep 4; touch {}", mark.display()) } }]))
    );
    let stop = async {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        m.acp.cancel_prompt(&m.agent, m.sid.clone()).await.unwrap();
    };
    let (reason, ()) = tokio::join!(m.turn(&words), stop);
    assert_eq!(reason, StopReason::Cancelled);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!mark.exists(), "the command went on after stop");
    assert_eq!(
        m.turn(&script(json!([{ "text": "after stop" }]))).await,
        StopReason::EndTurn
    );
    assert!(m.said().concat().contains("after stop"));
    println!("stop works and the chat goes on");
    if forwards {
        let began = std::time::Instant::now();
        let goal = script(
            json!([{ "text": "goal work", "tool": "shell", "args": { "command": "sleep 6" } }]),
        );
        assert_eq!(m.turn(&format!("/goal {goal}")).await, StopReason::EndTurn);
        println!("/goal turn took {:?}", began.elapsed());
        assert!(began.elapsed() < Duration::from_secs(5));
        m.until("goal work", |m| m.working().last() == Some(&true))
            .await;
        assert_eq!(m.turn("/goal pause").await, StopReason::EndTurn);
        m.until("goal paused", |m| m.working().last() == Some(&false))
            .await;
        assert_eq!(m.turn("/goal clear").await, StopReason::EndTurn);
        assert_eq!(notices(&m), 1);
        println!("goal paused and cleared");
    }
    let _ = m.acp.kill(&m.agent).await;

    let (m, _) = live(SubagentSessions::Orchestrated).await;
    assert_eq!(
        m.turn(&launch(json!([{ "delay": 1500, "text": "kid done" }])))
            .await,
        StopReason::EndTurn
    );
    println!("run said: {:?}", m.said().concat());
    assert!(m.said().concat().contains("FOLLOW-UP"));
    assert!(!m.said().concat().contains("kid done"));
    let _ = m.acp.kill(&m.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_goes_on_outside_its_turn() {
    let _serial = crate::acp::manager::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(mock) = Mock::start(SubagentSessions::Advertise).await else {
        return;
    };
    assert_eq!(mock.turn("/goal ship it").await, StopReason::EndTurn);
    mock.until("idle", |m| m.working() == [true, false]).await;
    assert_eq!(mock.said(), ["reviewed"]);
    let _ = mock.acp.kill(&mock.agent).await;
}
