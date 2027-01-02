//! Requests of native subagents that outlive their chat's turn, through the
//! production connection and the relay's tickets. A scripted mock adapter
//! (python3, stdio JSON-RPC) runs the steps a prompt names, and the steps in
//! `MOCK_CONTROL` while no turn runs. It reports each answer as chat text.

use std::time::Duration;

use serde_json::Value;

use super::*;
use crate::web::permissions::{PermissionRendezvous, QuestionRendezvous};
use crate::web::sink::ClientId;
use crate::web::WsRelaySink;

const MOCK: &str = r#"
import json, os, sys, threading, time

lock = threading.Lock()
control = os.environ["MOCK_CONTROL"]
asked = {}
turn = None
counter = 1000

def send(obj):
    with lock:
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()

def update(sid, body):
    send({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": sid, "update": body}})

def say(text):
    update("chat", {"sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": text}})

def state(child, body, parent="chat"):
    update(parent, {"sessionUpdate": "subagent_update", "sessionId": child, "state": body})

def ask(method, params, name):
    global counter
    counter += 1
    asked[counter] = name
    send({"jsonrpc": "2.0", "id": counter, "method": method, "params": params})

def end(reason):
    global turn
    send({"jsonrpc": "2.0", "id": turn, "result": {"stopReason": reason}})
    turn = None

def run(steps):
    for step in steps.split(","):
        verb, _, arg = step.partition(":")
        if verb == "spawn":
            update("chat", {"sessionUpdate": "subagent_update", "sessionId": arg,
                            "title": arg, "capabilities": {"cancel": {}},
                            "state": {"state": "running"}})
        elif verb == "perm":
            state(arg, {"state": "requires_action"}) if arg != "chat" else None
            ask("session/request_permission", {"sessionId": arg,
                "toolCall": {"toolCallId": "tc-" + arg, "title": "edit", "kind": "edit"},
                "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}, step)
        elif verb == "elicit":
            ask("elicitation/create", {"sessionId": arg, "mode": "url",
                "elicitationId": "e-" + arg, "url": "https://example.com/login",
                "message": "Open this link"}, step)
        elif verb == "ask":
            ask("_session/question", {"sessionId": arg, "question": "Which?",
                "options": [{"value": "a", "label": "A"}]}, step)
        elif verb == "idle":
            state(arg, {"state": "idle", "stopReason": "end_turn"})
        elif verb == "end":
            end("end_turn")
        elif verb == "fail":
            send({"jsonrpc": "2.0", "id": turn,
                  "error": {"code": -32603, "message": "boom"}})
        elif verb == "task":
            for view in ("chat", arg):
                update(view, {"sessionUpdate": "session_message", "messageId": "m1",
                              "senderSessionId": "chat", "recipientSessionId": arg,
                              "content": [{"type": "text", "text": "Read the repo"}]})

def watch():
    while True:
        time.sleep(0.02)
        if os.path.exists(control):
            with open(control) as handle:
                steps = handle.read()
            os.remove(control)
            run(steps)

threading.Thread(target=watch, daemon=True).start()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1, "authMethods": [],
            "agentInfo": {"name": "@agentclientprotocol/claude-agent-acp", "version": "0.120.1"},
            "agentCapabilities": {"sessionCapabilities": {"close": {}}}}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "chat"}})
    elif method == "session/close":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/prompt":
        turn = rid
        run(msg["params"]["prompt"][0]["text"])
    elif method == "session/cancel":
        target = msg["params"]["sessionId"]
        if target == "chat":
            if turn is not None:
                end("cancelled")
        else:
            state(target, {"state": "idle", "stopReason": "cancelled"})
    elif method is None and rid in asked:
        result = msg.get("result", {})
        outcome = result.get("outcome") or {}
        answer = (outcome.get("optionId") or outcome.get("outcome")
                  or result.get("action")
                  or ("cancelled" if result.get("cancelled") else "answered"))
        say("%s=%s" % (asked.pop(rid), answer))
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

struct Rig {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    permissions: Arc<PermissionRendezvous>,
    questions: Arc<QuestionRendezvous>,
    persistence: Arc<SessionPersistence>,
    log: Arc<EventLog>,
    agent: AgentId,
    chat: SessionId,
    root: tempfile::TempDir,
    turns: std::sync::atomic::AtomicU32,
}

async fn rig() -> Option<Rig> {
    rig_of("chat").await
}

/// [`rig`] whose chat has the id `chat`.
async fn rig_of(chat: &str) -> Option<Rig> {
    let Some(python) = super::real_loop_tests::find_python() else {
        assert_eq!(
            std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref(),
            Ok("1"),
            "child request loop tests need python3 on PATH"
        );
        return None;
    };
    let root = tempfile::tempdir().expect("tempdir");
    let script = root.path().join("agent.py");
    let mock = MOCK.replace("\"chat\"", &format!("\"{chat}\""));
    std::fs::write(&script, mock).expect("script");
    let persistence = SessionPersistence::open(root.path().join("sessions"))
        .await
        .expect("persistence");
    let relay = Arc::new(WsRelaySink::with_persistence(256, persistence.clone()));
    let log = Arc::new(EventLog::default());
    let acp = Arc::new(AcpManager::with_persistence(
        vec![relay.clone(), log.clone()],
        persistence.clone(),
    ));
    let permissions = Arc::new(PermissionRendezvous::new(acp.clone()));
    let questions = Arc::new(QuestionRendezvous::new(acp.clone()));
    relay.set_rendezvous(permissions.clone());
    relay.set_question_rendezvous(questions.clone());
    let control = root.path().join("control").to_string_lossy().into_owned();
    let agent = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "mock".to_string(),
            command: python.to_string(),
            args: vec![
                "-u".to_string(),
                script.to_string_lossy().into_owned(),
                // Makes the host offer native subagents.
                "@agentclientprotocol/claude-agent-acp@0.120.1".to_string(),
            ],
            env: HashMap::from([("MOCK_CONTROL".to_string(), control)]),
            allow_terminal: false,
        })
        .await
        .expect("mock agent")
        .agent_id;
    let chat = acp
        .new_session(&agent, root.path().to_string_lossy().into_owned(), vec![])
        .await
        .expect("chat")
        .session_id;
    Some(Rig {
        acp,
        relay,
        permissions,
        questions,
        persistence,
        log,
        agent,
        chat,
        root,
        turns: Default::default(),
    })
}

async fn eventually<T>(what: &str, mut probe: impl FnMut() -> Option<T>) -> T {
    for _ in 0..750 {
        if let Some(found) = probe() {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

impl Rig {
    async fn start(&self, steps: &str) -> (String, StartedPrompt) {
        let n = self.turns.fetch_add(1, Ordering::SeqCst);
        let turn = format!("turn-{n}");
        let content = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(steps),
        )];
        let started = self
            .acp
            .start_prompt(
                &self.agent,
                self.chat.clone(),
                content,
                Some(turn.clone()),
                None,
            )
            .await
            .expect("turn starts");
        (turn, started)
    }

    async fn finish(&self, started: StartedPrompt) -> Result<StopReason, String> {
        tokio::time::timeout(Duration::from_secs(30), self.acp.wait_prompt(started))
            .await
            .expect("turn ends")
    }

    async fn turn(&self, steps: &str) -> Result<StopReason, String> {
        let (_, started) = self.start(steps).await;
        self.finish(started).await
    }

    /// Steps the mock runs on its own.
    fn later(&self, steps: &str) {
        let draft = self.root.path().join("draft");
        std::fs::write(&draft, steps).expect("draft");
        std::fs::rename(&draft, self.root.path().join("control")).expect("control");
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        let log = self.log.0.lock();
        log.iter()
            .filter(|(seen, _)| seen == kind)
            .map(|(_, payload)| payload.clone())
            .collect()
    }

    async fn event(&self, kind: &str, nth: usize) -> Value {
        eventually(kind, || self.events(kind).get(nth).cloned()).await
    }

    fn said(&self) -> Vec<String> {
        self.events("acp:message_chunk")
            .iter()
            .filter_map(|chunk| chunk["content"]["text"].as_str().map(str::to_string))
            .collect()
    }

    async fn heard(&self, answer: &str) {
        eventually(answer, || {
            self.said().iter().any(|said| said == answer).then_some(())
        })
        .await;
    }

    /// Pending tickets of the chat: permissions, elicitations, questions.
    fn tickets(&self) -> (usize, usize, usize) {
        let chat = &self.chat.0;
        (
            self.permissions.pending_requests(chat).len(),
            self.relay.elicitations().pending_requests(chat).len(),
            self.questions.pending_requests(chat).len(),
        )
    }

    async fn tickets_become(&self, expected: (usize, usize, usize)) {
        eventually(&format!("tickets {expected:?}"), || {
            (self.tickets() == expected).then_some(())
        })
        .await;
    }

    async fn done(self) {
        let _ = self.acp.kill(&self.agent).await;
    }
}

fn id(event: &Value, key: &str) -> String {
    event[key].as_str().expect("an id").to_string()
}

const ALL: &str = "spawn:kid,perm:kid,elicit:kid,ask:kid";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn child_requests_outlive_a_normal_turn_end_and_take_answers() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(rig) = rig().await else { return };
    let stop = rig.turn(&format!("{ALL},perm:chat,elicit:chat,end")).await;
    assert_eq!(stop, Ok(StopReason::EndTurn));
    rig.heard("perm:chat=cancelled").await;
    rig.heard("elicit:chat=cancel").await;
    assert_eq!(rig.tickets(), (1, 1, 1), "only the child's requests stay");

    // A later turn that ends normally keeps them too.
    assert_eq!(rig.turn("end").await, Ok(StopReason::EndTurn));
    assert_eq!(rig.tickets(), (1, 1, 1));

    let permission = rig.permissions.pending_requests(&rig.chat.0).remove(0);
    assert_eq!(permission["subagentId"], "kid");
    assert_eq!(permission["sessionId"], rig.chat.0.as_str());
    let elicitation = rig
        .relay
        .elicitations()
        .pending_requests(&rig.chat.0)
        .remove(0);
    assert_eq!(elicitation["subagentId"], "kid");
    let question = rig.questions.pending_requests(&rig.chat.0).remove(0);
    assert_eq!(question["subagentId"], "kid");
    assert!(rig.event("acp:permission_request", 1).await["subagentId"].is_null());

    rig.permissions
        .try_respond(
            ClientId::new(),
            &id(&permission, "requestId"),
            Some("allow"),
        )
        .await
        .expect("the kept approval takes an answer");
    rig.acp
        .respond_elicitation(
            &rig.agent,
            id(&elicitation, "requestId"),
            "accept".to_string(),
            None,
        )
        .await
        .expect("the kept elicitation takes an answer");
    rig.questions
        .try_respond(
            ClientId::new(),
            &id(&question, "questionId"),
            Some(&["a".to_string()]),
        )
        .await
        .expect("the kept question takes an answer");
    rig.heard("perm:kid=allow").await;
    rig.heard("elicit:kid=accept").await;
    rig.heard("ask:kid=answered").await;
    rig.done().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn child_requests_after_the_turn_end_go_when_the_child_goes_idle() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(rig) = rig().await else { return };
    rig.turn("spawn:kid,spawn:other,end").await.expect("turn");
    rig.later("perm:kid,elicit:kid,ask:kid,perm:other");
    rig.tickets_become((2, 1, 1)).await;
    let permission = rig.event("acp:permission_request", 0).await;
    let elicitation = rig.event("acp:elicitation_request", 0).await;
    let question = rig.event("acp:question_request", 0).await;
    assert_eq!(permission["subagentId"], "kid");

    rig.later("idle:kid");
    rig.heard("perm:kid=cancelled").await;
    rig.heard("elicit:kid=cancel").await;
    rig.heard("ask:kid=cancelled").await;
    rig.tickets_become((1, 0, 0)).await;
    assert_eq!(
        rig.event("acp:permission_resolved", 0).await["requestId"],
        permission["requestId"]
    );
    assert_eq!(
        rig.event("acp:elicitation_cancelled", 0).await["requestId"],
        elicitation["requestId"]
    );
    assert_eq!(
        rig.event("acp:question_cancelled", 0).await["questionId"],
        question["questionId"]
    );
    // The other child's approval moved up and takes an answer.
    let other = rig.event("acp:permission_request", 1).await;
    rig.permissions
        .try_respond(ClientId::new(), &id(&other, "requestId"), Some("allow"))
        .await
        .expect("the other child's approval");
    rig.heard("perm:other=allow").await;
    rig.done().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_clears_child_requests_in_and_out_of_a_turn() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(rig) = rig().await else { return };
    rig.turn(&format!("{ALL},end")).await.expect("turn");
    assert_eq!(rig.tickets(), (1, 1, 1));
    rig.acp
        .cancel_prompt(&rig.agent, rig.chat.clone())
        .await
        .expect("cancel");
    rig.tickets_become((0, 0, 0)).await;
    rig.heard("perm:kid=cancelled").await;
    rig.event("acp:permission_resolved", 0).await;
    rig.event("acp:elicitation_cancelled", 0).await;
    rig.event("acp:question_cancelled", 0).await;

    // A cancel that names its turn, which then ends.
    let (turn, started) = rig.start("perm:kid,elicit:kid,ask:kid").await;
    rig.tickets_become((1, 1, 1)).await;
    assert!(rig
        .acp
        .cancel_turn(&rig.agent, rig.chat.clone(), turn)
        .await
        .expect("cancel turn"));
    assert_eq!(rig.finish(started).await, Ok(StopReason::Cancelled));
    rig.tickets_become((0, 0, 0)).await;
    rig.event("acp:permission_resolved", 1).await;
    rig.event("acp:elicitation_cancelled", 1).await;
    rig.done().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_turn_and_a_child_stop_clear_child_requests() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(rig) = rig().await else { return };
    assert!(rig.turn(&format!("{ALL},fail")).await.is_err());
    rig.heard("perm:kid=cancelled").await;
    rig.tickets_become((0, 0, 0)).await;
    rig.event("acp:permission_resolved", 0).await;
    rig.event("acp:elicitation_cancelled", 0).await;

    rig.later("perm:kid,elicit:kid");
    rig.tickets_become((1, 1, 0)).await;
    rig.acp
        .stop_subagent(&rig.agent, rig.chat.0.clone(), "kid".to_string())
        .await
        .expect("stop");
    rig.tickets_become((0, 0, 0)).await;
    rig.event("acp:permission_resolved", 1).await;
    rig.event("acp:elicitation_cancelled", 1).await;
    rig.done().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_the_chat_clears_child_requests() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(rig) = rig().await else { return };
    rig.turn(&format!("{ALL},end")).await.expect("turn");
    assert_eq!(rig.tickets(), (1, 1, 1));
    rig.acp
        .close_session(&rig.agent, rig.chat.clone())
        .await
        .expect("close");
    rig.tickets_become((0, 0, 0)).await;
    rig.event("acp:permission_resolved", 0).await;
    rig.event("acp:elicitation_cancelled", 0).await;
    rig.event("acp:question_cancelled", 0).await;
    rig.done().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_task_of_a_claude_child_is_emitted_and_persisted() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some(rig) = rig().await else { return };
    rig.turn("spawn:kid,task:kid,idle:kid,end")
        .await
        .expect("turn");
    let record = |event: &Value| event["update"]["_meta"]["termul/subagent"].clone();
    let live = rig.events("acp:tool_call_update");
    let last = live.iter().map(record).next_back().expect("a record");
    assert_eq!(last["prompt"], "Read the repo");
    assert_eq!(last["caps"]["usage"], false);
    let _ = rig.persistence.flush_session(&rig.chat.0).await;
    let saved = rig.persistence.replay_after(&rig.chat.0, 0).expect("log");
    let last = saved
        .iter()
        .map(|saved| record(&saved.payload))
        .rfind(|record| !record.is_null())
        .expect("a saved record");
    assert_eq!(last["activity"], "idle");
    assert_eq!(last["prompt"], "Read the repo");
    rig.done().await;
}

/// The ledger is what the person sees in Crew, and where an answer counts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_sub_agent_of_a_crew_member_asks_stays_in_the_ledger_after_the_turn() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let (name, chat) = ("child-asks-mia", "chat-child-asks-mia");
    let Some(rig) = rig_of(chat).await else {
        return;
    };
    let crew = crate::crew::installed_for_test();
    let mut member = crate::crew::test_member(name);
    member.approvals = crate::acp::orchestrator::SubagentApprovals::Ask;
    let view = crew.upsert_member(member, None).expect("member");
    let hire = view.state.member(name).expect("member").created_at;
    let member = crate::crew::MemberId::parse(name).expect("id");
    crew.set_member_chat(&member, hire, Some(chat))
        .expect("member chat");
    let entry = |id: &str| {
        let view = crew.requests.view();
        let entries = view["requests"].as_array().expect("requests");
        let found = entries.iter().find(|entry| entry["requestId"] == id);
        found.expect("an entry").clone()
    };

    let stop = rig.turn("spawn:kid,spawn:other,perm:kid,end").await;
    assert_eq!(stop, Ok(StopReason::EndTurn));
    let first = id(&rig.event("acp:permission_request", 0).await, "requestId");
    let asked = entry(&first);
    assert_eq!(asked["state"], "pending", "the turn is over");
    assert_eq!(asked["memberId"], name);
    assert_eq!(asked["sessionId"], chat);
    rig.permissions
        .try_respond(ClientId::new(), &first, Some("allow"))
        .await
        .expect("an answer");
    rig.heard("perm:kid=allow").await;
    eventually("the answer", || {
        (entry(&first)["state"] == "answered").then_some(())
    })
    .await;

    // One raised while no turn runs, whose sub-agent stops.
    rig.later("perm:other");
    let second = id(&rig.event("acp:permission_request", 1).await, "requestId");
    assert_eq!(entry(&second)["memberId"], name);
    rig.later("idle:other");
    rig.heard("perm:other=cancelled").await;
    eventually("the end", || {
        (entry(&second)["state"] == "expired").then_some(())
    })
    .await;
    rig.done().await;
}
