//! Requests that outlive their turn, through the production driver and relay:
//! async questions and the approvals of native subagents. A scripted mock
//! agent (python3, stdio JSON-RPC) runs the steps its prompt lists.

use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::web::permissions::PermissionRendezvous;
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnRequest, RunningPrompt,
    TurnOrigin,
};
use crate::web::sink::AcpEvent;
use crate::web::WsRelaySink;

/// A prompt is a JSON list of steps: `{"send": message}` sends a message,
/// `{"end": reason}` ends the turn. Any other prompt is answered with
/// `end_turn`. Every answer to a request and every prompt goes to the log.
const MOCK: &str = r#"
import json, os, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def log(entry):
    with open(os.environ["MOCK_LOG"], "a") as f:
        f.write(json.dumps(entry) + "\n")

def run(steps, rid):
    for step in steps:
        if "send" in step:
            send(dict(step["send"], jsonrpc="2.0"))
        elif "end" in step:
            send({"jsonrpc": "2.0", "id": rid, "result": {"stopReason": step["end"]}})

on_cancel = {}
prompt = None
for line in sys.stdin:
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": 1, "authMethods": [],
              "agentCapabilities": {"sessionCapabilities": {"close": {}}}}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": os.environ.get("MOCK_SESSION", "chat")}})
    elif method == "session/close":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/prompt":
        text = msg["params"]["prompt"][0]["text"]
        log({"prompt": text})
        prompt = rid
        try:
            script = json.loads(text)
        except ValueError:
            script = {"steps": [{"end": "end_turn"}]}
        on_cancel.update(script.get("onCancel", {}))
        run(script["steps"], rid)
    elif method == "session/cancel":
        target = msg["params"]["sessionId"]
        run(on_cancel.pop(target, []), prompt)
    elif method is None:
        log({"id": rid, "result": msg.get("result")})
"#;

#[derive(Default)]
struct EventLog(Mutex<Vec<AcpEvent>>);

impl EventSink for EventLog {
    fn emit(&self, event: &AcpEvent) {
        self.0.lock().push(event.clone());
    }
}

struct Chat {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    rendezvous: Arc<PermissionRendezvous>,
    log: Arc<EventLog>,
    agent: AgentId,
    session: SessionId,
    dir: tempfile::TempDir,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

fn update(session: &str, update: Value) -> Value {
    json!({ "send": { "method": "session/update", "params": { "sessionId": session, "update": update } } })
}

fn ask(id: u32, session: &str) -> Value {
    json!({ "send": { "id": id, "method": "session/request_permission", "params": {
        "sessionId": session,
        "toolCall": { "toolCallId": format!("call-{id}"), "title": "Run tests", "kind": "execute" },
        "options": [{ "optionId": "allow", "name": "Allow", "kind": "allow_once" }],
    } } })
}

fn elicit(id: u32, delivery: Option<&str>) -> Value {
    let mut params = json!({
        "sessionId": "chat", "mode": "form", "message": "Which environment?",
        "requestedSchema": { "type": "object", "properties": {
            "question_0": { "type": "string", "title": "Which environment?",
                "oneOf": [{ "const": "Staging", "title": "Staging" }, { "const": "Prod", "title": "Prod" }] },
        } },
    });
    if let Some(delivery) = delivery {
        params["_meta"] = json!({ "codex": { "delivery": delivery } });
    }
    json!({ "send": { "id": id, "method": "elicitation/create", "params": params } })
}

fn child(id: &str, state: Value) -> Value {
    update(
        "chat",
        json!({ "sessionUpdate": "subagent_update", "sessionId": id, "title": id,
                "capabilities": { "cancel": {} }, "state": state }),
    )
}

fn running() -> Value {
    json!({ "state": "running" })
}

fn idle() -> Value {
    json!({ "state": "idle", "stopReason": "end_turn" })
}

fn end(reason: &str) -> Value {
    json!({ "end": reason })
}

fn ready() -> Value {
    update(
        "chat",
        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "ready" } }),
    )
}

fn ids(requests: &[Value]) -> Vec<String> {
    requests
        .iter()
        .map(|r| r["requestId"].as_str().unwrap_or_default().to_string())
        .collect()
}

impl Chat {
    async fn start() -> Option<Self> {
        Self::start_as("chat").await
    }

    async fn start_as(name: &str) -> Option<Self> {
        let Some(python) = super::real_loop_tests::find_python() else {
            if std::env::var(super::real_loop_tests::SKIP_ENV).as_deref() == Ok("1") {
                return None;
            }
            panic!("loop tests need python3 on PATH");
        };
        let serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("agent.py");
        std::fs::write(&script, MOCK).expect("script");
        let log = Arc::new(EventLog::default());
        let relay = Arc::new(WsRelaySink::new());
        let acp = Arc::new(AcpManager::new(vec![relay.clone(), log.clone()]));
        let rendezvous = Arc::new(PermissionRendezvous::new(acp.clone()));
        relay.set_rendezvous(rendezvous.clone());
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let agent = acp
            .spawn(AgentConfig {
                config_id: None,
                name: "mock".to_string(),
                command: python.to_string(),
                args: vec![
                    "-u".to_string(),
                    path("agent.py"),
                    // Makes the host offer native subagents.
                    "@agentclientprotocol/codex-acp@2.18.0".to_string(),
                ],
                env: HashMap::from([
                    ("MOCK_LOG".to_string(), path("log")),
                    ("MOCK_SESSION".to_string(), name.to_string()),
                ]),
                allow_terminal: false,
            })
            .await
            .expect("mock agent")
            .agent_id;
        let cwd = dir.path().to_string_lossy().into_owned();
        let session = acp
            .new_session(&agent, cwd, vec![])
            .await
            .expect("mock session")
            .session_id;
        relay.seed_session_for_test(&session.0);
        Some(Self {
            acp,
            relay,
            rendezvous,
            log,
            agent,
            session,
            dir,
            _serial: serial,
        })
    }

    async fn begin(&self, turn: &str, script: Value) -> RunningPrompt {
        let blocks = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(script.to_string()),
        )];
        let request = PromptTurnRequest {
            agent_id: self.agent.clone(),
            session_id: self.session.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(turn.to_string()),
            origin: TurnOrigin::User,
        };
        match accept_prompt_turn(&self.acp, &self.relay, request).await {
            Ok(PromptAdmission::Running(running)) => running,
            _ => panic!("the turn did not start"),
        }
    }

    async fn finish(&self, turn: RunningPrompt) -> StopReason {
        tokio::time::timeout(
            Duration::from_secs(30),
            complete_prompt_turn(&self.acp, turn),
        )
        .await
        .expect("turn bounded")
        .expect("turn completes")
    }

    async fn run(&self, turn: &str, script: Value) -> StopReason {
        let turn = self.begin(turn, script).await;
        self.finish(turn).await
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        let log = self.log.0.lock();
        log.iter()
            .filter(|e| e.type_ == kind)
            .map(|e| e.payload.clone())
            .collect()
    }

    fn last(&self, kind: &str) -> Value {
        self.events(kind)
            .pop()
            .unwrap_or_else(|| panic!("no {kind}"))
    }

    async fn wait_ready(&self) {
        for _ in 0..2000 {
            if !self.events("acp:message_chunk").is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("the turn did not get ready");
    }

    fn agent_log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("log"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// What the agent heard for its request `id`, once it heard it.
    async fn heard(&self, id: u32) -> Value {
        for _ in 0..2000 {
            if let Some(entry) = self.agent_log().into_iter().find(|e| e["id"] == id) {
                return entry["result"].clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("the agent heard nothing for request {id}");
    }

    fn unanswered(&self, id: u32) -> bool {
        !self.agent_log().iter().any(|e| e["id"] == id)
    }

    async fn answer(&self, id: &str, action: &str, content: Option<Value>) -> Result<(), String> {
        let content = content.and_then(|c| c.as_object().cloned());
        self.acp
            .respond_elicitation(&self.agent, id.to_string(), action.to_string(), content)
            .await
    }

    fn listed_elicitations(&self) -> Vec<Value> {
        self.relay.elicitations().pending_requests(&self.session.0)
    }

    fn listed_permissions(&self) -> Vec<String> {
        ids(&self.rendezvous.pending_requests(&self.session.0))
    }

    async fn stop(self) {
        let _ = self.acp.kill(&self.agent).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_async_question_of_a_groups_chat_ends_with_its_turn() {
    const CHAT: &str = "async-question-in-a-group";
    let Some(chat) = Chat::start_as(CHAT).await else {
        return;
    };
    let (mut begun, mut question) = (ready(), elicit(1, Some("async")));
    begun["send"]["params"]["sessionId"] = json!(CHAT);
    question["send"]["params"]["sessionId"] = json!(CHAT);
    let script = json!({ "steps": [begun], "onCancel": { CHAT: [question, end("cancelled")] } });
    let turn = chat.begin("t1", script).await;
    chat.wait_ready().await;
    // Only now, so that the turn needs no member that can be made to ask.
    crate::crew::place::test_place_chat("asks-in-a-group", CHAT);
    chat.acp
        .cancel_prompt(&chat.agent, chat.session.clone())
        .await
        .expect("stopped");
    chat.finish(turn).await;
    assert_eq!(chat.heard(1).await["action"], "cancel");
    let asked = chat.last("acp:elicitation_request");
    assert!(asked.get("asyncDelivery").is_none(), "{asked}");
    assert_eq!(chat.listed_elicitations(), Vec::<Value>::new());
    chat.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_async_question_outlives_its_turn_and_a_blocking_one_does_not() {
    let Some(chat) = Chat::start().await else {
        return;
    };
    let steps = json!({ "steps": [elicit(1, Some("async")), elicit(2, None), end("end_turn")] });
    assert_eq!(chat.run("t1", steps).await, StopReason::EndTurn);
    let asked = chat.events("acp:elicitation_request");
    assert_eq!(asked[0]["asyncDelivery"], true);
    assert!(asked[1].get("asyncDelivery").is_none(), "absent when unset");
    assert_eq!(chat.heard(2).await["action"], "cancel");
    assert!(chat.unanswered(1));

    // A reconnect lists it with its flag.
    let listed = chat.listed_elicitations();
    assert_eq!(listed, [asked[0].clone()]);

    // A later turn, and a stop of it, leave it open too.
    let turn = chat
        .begin(
            "t2",
            json!({ "steps": [ready()], "onCancel": { "chat": [end("cancelled")] } }),
        )
        .await;
    chat.wait_ready().await;
    chat.acp
        .cancel_prompt(&chat.agent, chat.session.clone())
        .await
        .expect("stopped");
    assert_eq!(chat.finish(turn).await, StopReason::Cancelled);
    assert_eq!(chat.listed_elicitations(), listed);

    let id = ids(&listed).remove(0);
    let content = json!({ "question_0": "Staging" });
    chat.answer(&id, "accept", Some(content.clone()))
        .await
        .expect("answered while idle");
    let heard = chat.heard(1).await;
    assert_eq!(
        (&heard["action"], &heard["content"]),
        (&json!("accept"), &content)
    );
    // Handed to the agent while idle, the turn it starts counts as work.
    assert_eq!(chat.last("acp:agent_working")["working"], true);
    chat.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_async_question_goes_with_its_session() {
    let Some(chat) = Chat::start().await else {
        return;
    };
    let steps = json!({ "steps": [elicit(1, Some("async")), end("end_turn")] });
    chat.run("t1", steps).await;
    let id = ids(&chat.listed_elicitations()).pop().expect("still open");
    chat.acp
        .close_session(&chat.agent, chat.session.clone())
        .await
        .expect("closed");
    assert_eq!(chat.heard(1).await["action"], "cancel");
    assert!(chat.listed_elicitations().is_empty());
    assert!(chat.answer(&id, "accept", None).await.is_err());
    chat.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_childs_approval_outlives_a_normal_turn_end_until_the_child_is_idle() {
    let Some(chat) = Chat::start().await else {
        return;
    };
    let steps = json!({ "steps": [
        child("kid", running()), ask(1, "chat"), ask(2, "kid"), end("end_turn"),
    ], "onCancel": { "kid": [child("kid", idle())] } });
    chat.run("t1", steps).await;
    let asked = chat.events("acp:permission_request");
    assert!(asked[0].get("subagentId").is_none());
    assert_eq!(asked[1]["subagentId"], "kid");
    assert_eq!(asked[1]["sessionId"], "chat");
    let kept = asked[1]["requestId"].as_str().unwrap().to_string();
    assert_eq!(chat.heard(1).await["outcome"]["outcome"], "cancelled");
    assert!(chat.unanswered(2));
    assert_eq!(chat.listed_permissions(), std::slice::from_ref(&kept));

    // The next turn's end keeps it as well.
    chat.run("t2", json!({ "steps": [end("end_turn")] })).await;
    assert_eq!(chat.listed_permissions(), std::slice::from_ref(&kept));

    chat.acp
        .stop_subagent(&chat.agent, "chat".into(), "kid".into())
        .await
        .expect("stop sent");
    assert_eq!(chat.heard(2).await["outcome"]["outcome"], "cancelled");
    assert_eq!(
        chat.last("acp:permission_resolved")["requestId"],
        kept.as_str()
    );
    assert!(chat.listed_permissions().is_empty());
    chat.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_kept_approval_can_be_answered_after_the_turn() {
    let Some(chat) = Chat::start().await else {
        return;
    };
    let steps = json!({ "steps": [child("kid", running()), ask(1, "kid"), end("end_turn")] });
    chat.run("t1", steps).await;
    let kept = chat.listed_permissions().pop().expect("kept");
    chat.acp
        .respond_permission(&chat.agent, kept, Some("allow".into()))
        .await
        .expect("answered");
    assert_eq!(chat.heard(1).await["outcome"]["optionId"], "allow");
    chat.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_child_that_goes_idle_in_the_turn_loses_its_approval() {
    let Some(chat) = Chat::start().await else {
        return;
    };
    let steps = json!({ "steps": [
        child("kid", running()), child("other", running()), ask(1, "kid"), ask(2, "other"),
        child("kid", idle()), end("end_turn"),
    ] });
    chat.run("t1", steps).await;
    assert_eq!(chat.heard(1).await["outcome"]["outcome"], "cancelled");
    let asked = ids(&chat.events("acp:permission_request"));
    assert_eq!(
        chat.last("acp:permission_resolved")["requestId"],
        asked[0].as_str()
    );
    assert_eq!(chat.listed_permissions(), [asked[1].clone()]);
    chat.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_or_a_close_clears_kept_approvals() {
    let Some(chat) = Chat::start().await else {
        return;
    };
    let steps = json!({ "steps": [child("kid", running()), ask(1, "kid"), end("end_turn")] });
    chat.run("t1", steps).await;
    assert_eq!(chat.listed_permissions().len(), 1);
    chat.acp
        .cancel_prompt(&chat.agent, chat.session.clone())
        .await
        .expect("cancelled");
    assert_eq!(chat.heard(1).await["outcome"]["outcome"], "cancelled");
    assert!(chat.listed_permissions().is_empty());

    // A stop during a turn, also when the agent still ends it normally.
    let turn = chat
        .begin(
            "t2",
            json!({ "steps": [ask(2, "kid"), ready()], "onCancel": { "chat": [end("end_turn")] } }),
        )
        .await;
    chat.wait_ready().await;
    assert!(chat
        .acp
        .cancel_turn(&chat.agent, chat.session.clone(), "t2".into())
        .await
        .expect("stopped"));
    chat.finish(turn).await;
    assert_eq!(chat.heard(2).await["outcome"]["outcome"], "cancelled");
    assert!(chat.listed_permissions().is_empty());

    // The agent itself ends the turn as cancelled.
    chat.run("t3", json!({ "steps": [ask(3, "kid"), end("cancelled")] }))
        .await;
    assert_eq!(chat.heard(3).await["outcome"]["outcome"], "cancelled");
    assert!(chat.listed_permissions().is_empty());

    chat.run("t4", json!({ "steps": [ask(4, "kid"), end("end_turn")] }))
        .await;
    assert_eq!(chat.listed_permissions().len(), 1);
    chat.acp
        .close_session(&chat.agent, chat.session.clone())
        .await
        .expect("closed");
    assert_eq!(chat.heard(4).await["outcome"]["outcome"], "cancelled");
    assert!(chat.listed_permissions().is_empty());
    chat.stop().await;
}

impl Chat {
    async fn deliver(&self, id: &str) -> Option<Result<(), String>> {
        let content = json!({ "question_0": "Staging" });
        crate::acp::async_answer::deliver(
            &self.acp,
            &self.relay,
            &self.agent,
            id,
            "accept",
            content.as_object(),
        )
        .await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_idle_answer_starts_an_owned_turn_and_a_busy_one_joins_the_turn() {
    let Some(chat) = Chat::start().await else {
        return;
    };
    let steps =
        json!({ "steps": [elicit(1, Some("async")), elicit(2, Some("async")), end("end_turn")] });
    chat.run("t1", steps).await;
    let open = ids(&chat.listed_elicitations());

    assert_eq!(chat.deliver(&open[0]).await, Some(Ok(())));
    assert_eq!(chat.deliver(&open[0]).await, None, "one answer delivers it");
    let closed = chat.heard(1).await;
    assert_eq!(closed["action"], "accept");
    assert!(
        closed["content"].as_object().is_none_or(|c| c.is_empty()),
        "{closed}"
    );
    chat.acp
        .wait_turn_idle(&chat.agent, chat.session.clone())
        .await
        .expect("idle");
    assert!(chat
        .agent_log()
        .iter()
        .any(|e| e["prompt"] == "> Which environment?\n\nStaging"));
    let ended = chat.last("acp:prompt_complete");
    assert!(ended["turnId"]
        .as_str()
        .unwrap()
        .starts_with("async-answer-"));
    assert!(chat.events("acp:agent_working").is_empty());

    let turn = chat
        .begin(
            "t2",
            json!({ "steps": [ready()], "onCancel": { "chat": [end("cancelled")] } }),
        )
        .await;
    chat.wait_ready().await;
    assert_eq!(chat.deliver(&open[1]).await, Some(Ok(())));
    assert_eq!(chat.heard(2).await["content"]["question_0"], "Staging");
    chat.acp
        .cancel_prompt(&chat.agent, chat.session.clone())
        .await
        .expect("stopped");
    chat.finish(turn).await;
    chat.stop().await;
}
