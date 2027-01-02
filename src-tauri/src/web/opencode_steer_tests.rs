//! Prompts and steers for OpenCode through the real driver, relay and store.
//! A scripted agent (python3) answers as OpenCode 2.7 does.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::ContentBlock;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
use crate::acp::{
    AcpManager, AgentConfig, AgentId, SessionCreationContext, SessionId, SessionPersistence,
    SteerResult,
};
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest, RunningPrompt,
    TurnOrigin,
};
use crate::web::steer_turn::{steer_turn, steer_within, SteerError, SteerRequest};
use crate::web::{EventStream, StreamItem, WsRelaySink};

const AGENT: &str = r#"
import json, os, sys, threading, time
lock = threading.Lock()
journal = sys.argv[1]
sid = "ses_mock"
running = None

def send(obj):
    obj["jsonrpc"] = "2.0"
    with lock:
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()

def reply(rid, result):
    send({"id": rid, "result": result})

def update(body):
    send({"method": "session/update", "params": {"sessionId": sid, "update": body}})

def say(mid, text):
    update({"sessionUpdate": "agent_message_chunk", "messageId": mid, "content": {"type": "text", "text": text}})

def later(fn):
    def run():
        time.sleep(0.4)
        fn()
    threading.Thread(target=run, daemon=True).start()

def end(rid):
    reply(rid, {"stopReason": "end_turn"})

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method == "_session/steering" and "text" not in params["prompt"][0]:
        # The adapter asks whether work goes on.
        send({"id": rid, "error": {"code": -32602, "message": "Invalid params: image content has no data or uri"}})
        continue
    with open(journal, "a") as f:
        f.write(json.dumps(msg) + "\n")
    if method == "initialize":
        reply(rid, {"protocolVersion": 1, "agentCapabilities": {"loadSession": True, "promptCapabilities": {"image": True, "embeddedContext": True}},
                    "authMethods": [], "_meta": {"steering": {"supported": True}},
                    "agentInfo": {"name": "OpenCode", "version": "2.7.0"}})
    elif method == "session/new":
        reply(rid, {"sessionId": sid})
        update({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": n, "description": ""} for n in ["review", "compact", "report"]]})
    elif method == "session/prompt":
        text = params["prompt"][0]["text"]
        if text == "hold":
            running = rid
            say("m1", "one ")
        elif text == "wake":
            end(rid)
            later(lambda: say("w1", "woke"))
        else:
            say("m0", "ok")
            end(rid)
    elif method == "_session/steering":
        text = params["prompt"][0]["text"]
        if text == "slow":
            later(lambda r=rid: reply(r, {"outcome": "injected"}))
        elif text == "finish" and running is not None:
            reply(rid, {"outcome": "injected"})
            say("m1", "two")
            say("m2", "done")
            end(running)
            running = None
        else:
            reply(rid, {"outcome": "injected"})
    elif method == "session/cancel" and running is not None:
        reply(running, {"stopReason": "cancelled"})
        running = None
    elif rid is not None and method is not None:
        reply(rid, {})
"#;

struct Host {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    store: Arc<SessionPersistence>,
    agent: AgentId,
    session: SessionId,
    rx: EventStream,
    dir: tempfile::TempDir,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

fn blocks(value: Value) -> Vec<ContentBlock> {
    serde_json::from_value(value).unwrap()
}

fn t(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

impl Host {
    async fn start() -> Option<Self> {
        let Some(python) = find_python() else {
            assert_eq!(std::env::var(SKIP_ENV).as_deref(), Ok("1"), "needs python3");
            return None;
        };
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("agent.py"), AGENT).unwrap();
        std::fs::create_dir(path("work")).unwrap();
        let store = SessionPersistence::open(dir.path().join("sessions"))
            .await
            .unwrap();
        let relay = Arc::new(WsRelaySink::with_persistence(256, store.clone()));
        let acp = Arc::new(AcpManager::with_persistence(
            vec![relay.clone()],
            store.clone(),
        ));
        let mut env = std::collections::HashMap::new();
        for name in ["HOME", "USERPROFILE", "XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
            env.insert(name.to_string(), path("home"));
        }
        let spawned = acp
            .spawn(AgentConfig {
                config_id: Some("acp-registry:opencode".into()),
                name: "OpenCode".into(),
                command: python.into(),
                args: vec!["-u".into(), path("agent.py"), path("journal"), "acp".into()],
                env,
                allow_terminal: false,
            })
            .await
            .expect("the agent starts");
        let session = acp
            .new_session_with_context(
                &spawned.agent_id,
                path("work"),
                vec![],
                SessionCreationContext::default(),
            )
            .await
            .expect("a session")
            .session_id;
        relay.seed_session_for_test(&session.0);
        let (_client, rx, _, _) = relay
            .subscribe(&session.0, None, None, &CancellationToken::new())
            .await;
        Some(Self {
            acp,
            relay,
            store,
            agent: spawned.agent_id,
            session,
            rx,
            dir,
            _serial: serial,
        })
    }

    async fn prompt(&self, turn: &str, content: Value) -> RunningPrompt {
        let content = blocks(content);
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: self.session.clone(),
            record_content: crate::web::prompt_record::recorded(content.clone()),
            content,
            turn_id: Some(turn.into()),
            origin: TurnOrigin::User,
        };
        match accept_prompt_turn(&self.acp, &self.relay, request).await {
            Ok(PromptAdmission::Running(running)) => running,
            _ => panic!("the prompt starts"),
        }
    }

    fn steer(&self, id: &str, content: Value) -> SteerRequest {
        SteerRequest {
            agent_id: self.agent.clone(),
            session_id: self.session.clone(),
            content: blocks(content),
            steer_id: Some(id.into()),
        }
    }

    async fn until(&mut self, kind: &str) -> Value {
        loop {
            let item = tokio::time::timeout(Duration::from_secs(20), self.rx.recv())
                .await
                .expect(kind);
            let Some(StreamItem::Event(event)) = item else {
                panic!("the stream ended")
            };
            if event.type_ == kind {
                return event.payload.clone();
            }
        }
    }

    fn wire(&self, method: &str) -> Vec<Value> {
        let journal: PathBuf = self.dir.path().join("journal");
        std::fs::read_to_string(journal)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|frame| frame["method"] == method)
            .map(|frame| frame["params"]["prompt"].clone())
            .collect()
    }

    async fn recorded(&self, kind: &str) -> Vec<Value> {
        self.store.flush_all().await.unwrap();
        let records = self
            .store
            .replay_after_async(self.session.0.clone(), 0)
            .await
            .unwrap();
        records
            .into_iter()
            .filter(|r| r.type_ == kind)
            .map(|r| r.payload)
            .collect()
    }

    async fn finish(self) {
        let _ = self.acp.kill(&self.agent).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn context_marks_reach_the_adapter_and_stay_out_of_the_record() {
    let Some(host) = Host::start().await else {
        return;
    };
    let marked = json!({ "type": "text", "text": "ctx", "_meta": { "troupe/context": true } });
    let theirs =
        json!({ "type": "text", "text": "theirs", "annotations": { "audience": ["assistant"] } });
    let running = host.prompt("t1", json!([marked, theirs, t("hello")])).await;
    complete_prompt_turn(&host.acp, running).await.unwrap();

    let wire = host.wire("session/prompt").remove(0);
    assert_eq!(wire[0], theirs);
    assert_eq!(wire[1], t("hello"));
    assert_eq!(
        wire[2],
        json!({ "type": "text", "text": "ctx", "annotations": { "audience": ["assistant"] } })
    );
    let record = host.recorded("user_prompt").await.remove(0);
    assert_eq!(record["content"], json!([t("ctx"), theirs, t("hello")]));
    host.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steer_joins_work_outside_a_turn_and_is_recorded() {
    let Some(mut host) = Host::start().await else {
        return;
    };
    let idle = steer_turn(&host.acp, &host.relay, host.steer("a", json!([t("early")])))
        .await
        .unwrap();
    assert!(matches!(idle, SteerResult::PromptRequired { .. }));

    let running = host.prompt("t1", json!([t("wake")])).await;
    complete_prompt_turn(&host.acp, running).await.unwrap();
    assert_eq!(host.until("agent_working").await["working"], true);

    let result = steer_turn(&host.acp, &host.relay, host.steer("b", json!([t("join")])))
        .await
        .unwrap();
    assert_eq!(result, SteerResult::Injected { turn_id: None });
    let event = host.until("user_steer").await;
    assert_eq!(event["steerId"], "b");
    let record = host.recorded("user_steer").await.remove(0);
    assert_eq!(record["content"], json!([t("join")]));
    let payload = host
        .store
        .session_payload_async(&host.session.0)
        .await
        .unwrap();
    assert!(payload
        .messages
        .iter()
        .any(|m| m.steered && m.id == "steer:b"));
    host.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commands_wait_and_a_steer_follows_the_streaming_message() {
    let Some(mut host) = Host::start().await else {
        return;
    };
    let running = host.prompt("t1", json!([t("hold")])).await;
    host.until("message_chunk").await;

    for command in ["/compact", "/review main"] {
        let result = steer_turn(&host.acp, &host.relay, host.steer("c", json!([t(command)])))
            .await
            .unwrap();
        assert_eq!(
            result,
            SteerResult::PromptRequired {
                reason: Some("commandNeedsTurn".into())
            }
        );
    }
    assert!(host.wire("_session/steering").is_empty());

    steer_turn(
        &host.acp,
        &host.relay,
        host.steer("d", json!([t("finish")])),
    )
    .await
    .unwrap();
    complete_prompt_turn(&host.acp, running).await.unwrap();
    host.until("prompt_complete").await;
    let payload = host
        .store
        .session_payload_async(&host.session.0)
        .await
        .unwrap();
    let rows: Vec<(bool, &str)> = payload
        .messages
        .iter()
        .map(|m| (m.steered, m.blocks[0]["text"].as_str().unwrap()))
        .collect();
    assert_eq!(
        rows[..3],
        [(false, "hold"), (false, "one two"), (true, "finish")]
    );
    host.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unanswered_steer_is_uncertain_and_recorded_late() {
    let Some(mut host) = Host::start().await else {
        return;
    };
    let _running = host.prompt("t1", json!([t("hold")])).await;
    host.until("message_chunk").await;
    let request = host.steer("late", json!([t("slow")]));
    let result = steer_within(&host.acp, &host.relay, request, Duration::from_millis(50)).await;
    assert!(
        matches!(result, Err(SteerError::Uncertain(_))),
        "{result:?}"
    );
    assert_eq!(host.until("user_steer").await["steerId"], "late");
    host.finish().await;
}
