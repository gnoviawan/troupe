//! A crew member's permission requests through the production driver: which
//! turn the ledger says raised one, that a turn for a group which asks takes
//! the member's `AllowAll` away, and which calls of the host's own tools ask.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::session::{ClosingReservation, ReopenRefused};
use crate::acp::work_turn::WorkTurn;
use crate::crew::MemberId;
use crate::web::sink::{AcpEvent, EventSink};

#[path = "crew_places_loop_tests.rs"]
mod crew_places_loop_tests;
#[path = "crew_rooms_loop_tests.rs"]
mod crew_rooms_loop_tests;

/// Asks for one tool per prompt, the one the prompt names, and ends the turn
/// with `end_turn` when it was allowed. `held` ends its turn, and `late` asks
/// after its turn, once the file `go` is in the folder of the session. `leaves`
/// asks, and ends its turn without an answer once that file is there. A close
/// or a delete waits for it too, and so does the mode `acts-at-once`, in which
/// it first asks for a tool. With `native` its own sub-agent asks, which goes on
/// from turn to turn, and with `native-told` once the chat wrote to it. With
/// `native-ends` that one is done, and the member itself asks. `native-late` is
/// the same, and asks like `late`. The sub-agent of `brief` starts and ends
/// first. `serves` leaves a command running and asks for another one, and
/// `served` ends that.
const MOCK_MEMBER: &str = r#"
import json, os, sys, time

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def tells(session, update):
    send({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": session, "update": update}})

calls = {
    "edit": {"kind": "edit", "title": "Edit notes", "rawInput": {"file_path": "notes.md"},
             "_meta": {"claudeCode": {"toolName": "Edit"}}},
    "command": {"kind": "execute", "title": "ls", "rawInput": {"command": "ls"},
                "_meta": {"claudeCode": {"toolName": "Bash"}}},
    "host-tool": {"kind": "other", "title": "mcp__troupe__crew_hand_off", "rawInput": {},
                  "_meta": {"claudeCode": {"toolName": "mcp__troupe__crew_hand_off",
                            "mcpServer": {"name": "troupe", "source": "dynamic"}}}},
    "users-tool": {"kind": "other", "title": "mcp__troupe__crew_hand_off", "rawInput": {},
                   "_meta": {"claudeCode": {"toolName": "mcp__troupe__crew_hand_off",
                             "mcpServer": {"name": "troupe", "source": "user"}}}},
    "codex-tool": {"kind": "execute", "title": "mcp.troupe.crew_hand_off",
                  "rawInput": {"server": "troupe", "tool": "crew_hand_off", "arguments": {}},
                  "_meta": {"is_mcp_tool_call": True}},
    "codex-mail": {"kind": "execute", "title": "My Mail: send_email",
                  "rawInput": {"server": "My Mail", "tool": "send_email",
                               "arguments": {"to": "orders@roaster.example",
                                             "body": "Twelve bags, please."}},
                  "_meta": {"is_mcp_tool_call": True}},
}
homes = {}

def wait(session):
    go = os.path.join(homes[session], "go")
    for _ in range(6000):
        if os.path.exists(go):
            os.remove(go)
            return
        time.sleep(0.01)

pending_prompt = None
count = 0
asked_in = None

def ask(session, call):
    global count, asked_in
    count += 1
    asked_in = session
    send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update":
          dict(call, sessionUpdate="tool_call", toolCallId="call-%d" % count, status="pending")}})
    send({"jsonrpc": "2.0", "id": 900 + count, "method": "session/request_permission",
          "params": {"sessionId": session,
                     "toolCall": {"toolCallId": "call-%d" % count, "kind": call["kind"],
                                  "_meta": call["_meta"]},
                     "options": [{"optionId": "allow", "name": "Allow",
                                  "kind": "allow_once"}]}})

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1, "authMethods": [],
            "agentCapabilities": {"sessionCapabilities": {"close": {}, "delete": {}}}}})
    elif method == "session/new":
        home = msg["params"]["cwd"]
        session = home.rsplit("/", 1)[-1]
        homes[session] = home
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": session}})
    elif method == "session/set_mode":
        if msg["params"]["modeId"] == "acts-at-once":
            ask(msg["params"]["sessionId"], calls["edit"])
            wait(msg["params"]["sessionId"])
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method in ("session/close", "session/delete"):
        wait(msg["params"]["sessionId"])
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/prompt":
        session = msg["params"]["sessionId"]
        tool = msg["params"]["prompt"][0]["text"]
        ended = {"jsonrpc": "2.0", "id": rid, "result": {"stopReason": "end_turn"}}
        if tool == "held":
            wait(session)
            send(ended)
            continue
        for state in {"native-ends": ["idle"], "native-late": ["idle"],
                      "brief": ["running", "idle"]}.get(tool, []):
            of = "-brief" if tool == "brief" else "-native"
            tells(session, {"sessionUpdate": "subagent_update", "sessionId": session + of,
                            "title": "Helper", "state": {"state": state}})
        if tool in ("late", "native-late"):
            send(ended)
            wait(session)
        if tool == "serves":
            tells(session, {"sessionUpdate": "tool_call", "toolCallId": "server", "title": "serve",
                            "kind": "execute", "status": "in_progress"})
        if tool == "served":
            tells(session, {"sessionUpdate": "tool_call_update", "toolCallId": "server",
                            "status": "completed"})
        chat = session
        if tool in ("native", "native-told"):
            session = chat + "-native"
            tells(chat, {"sessionUpdate": "subagent_update", "sessionId": session,
                         "title": "Helper", "state": {"state": "running"}})
        for view in (chat, session) if tool == "native-told" else ():
            tells(view, {"sessionUpdate": "session_message", "messageId": "sent-%d" % (count + 1),
                         "senderSessionId": chat, "recipientSessionId": session,
                         "content": [{"type": "text", "text": "Do this too"}]})
        ask(session, calls["command"] if tool == "serves" else calls.get(tool, calls["edit"]))
        pending_prompt = None if tool in ("late", "leaves", "native-late") else rid
        if tool == "leaves":
            wait(session)
            send(ended)
    elif "result" in msg and rid == 900 + count and pending_prompt is not None:
        outcome = msg["result"].get("outcome", {})
        reason = "end_turn" if outcome.get("optionId") == "allow" else "refusal"
        # A call that stays open would count as a command that still runs.
        tells(asked_in, {"sessionUpdate": "tool_call_update", "toolCallId": "call-%d" % count,
                         "status": "completed"})
        send({"jsonrpc": "2.0", "id": pending_prompt, "result": {"stopReason": reason}})
"#;

#[derive(Default)]
struct Asked(Mutex<Vec<Value>>);

impl EventSink for Asked {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == "acp:permission_request" {
            self.0.lock().push(event.payload.clone());
        }
    }
}

/// The turn ids of the turns that clients hear the end of.
#[derive(Default)]
struct Ends(Mutex<Vec<Value>>);

impl EventSink for Ends {
    fn emit(&self, event: &AcpEvent) {
        if event.type_ == "acp:prompt_complete" {
            self.0.lock().push(event.payload["turnId"].clone());
        }
    }
}

struct Member {
    acp: Arc<AcpManager>,
    agent: AgentId,
    chat: SessionId,
    asked: Arc<Asked>,
    dir: tempfile::TempDir,
}

async fn spawn(acp: &AcpManager, dir: &std::path::Path) -> AgentId {
    let python = super::real_loop_tests::find_python().expect("python3 on PATH");
    let script = dir.join("agent.py");
    std::fs::write(&script, MOCK_MEMBER).expect("script");
    let spawned = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "mock".to_string(),
            command: python.to_string(),
            args: vec!["-u".to_string(), script.to_string_lossy().into_owned()],
            env: HashMap::new(),
            allow_terminal: false,
        })
        .await;
    spawned.expect("mock agent").agent_id
}

/// The first request the user was asked.
async fn first_of(asked: &Asked) -> Value {
    for _ in 0..2000 {
        if let Some(request) = asked.0.lock().first() {
            return request.clone();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the member did not ask");
}

fn said(tool: &str) -> Vec<ContentBlock> {
    vec![ContentBlock::Text(
        agent_client_protocol::schema::v1::TextContent::new(tool),
    )]
}

impl Member {
    /// A member that is allowed everything, with its home chat on a real
    /// connection.
    async fn start(name: &str) -> Self {
        Self::start_with(name, vec![]).await
    }

    /// [`Self::start`] on a manager that also tells `sinks`.
    async fn start_with(name: &str, sinks: Vec<Arc<dyn EventSink>>) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let home = dir.path().join(format!("{name}-chat"));
        std::fs::create_dir(&home).expect("home");
        let asked = Arc::new(Asked::default());
        let mut all: Vec<Arc<dyn EventSink>> = vec![asked.clone()];
        all.extend(sinks);
        let acp = Arc::new(AcpManager::new(all));
        let agent = spawn(&acp, dir.path()).await;
        let created = acp
            .new_session_with_context(
                &agent,
                home.to_string_lossy().into_owned(),
                vec![],
                SessionCreationContext::default(),
            )
            .await
            .expect("home chat");

        let crew = crate::crew::installed_for_test();
        let mut member = crate::crew::test_member(name);
        member.approvals = SubagentApprovals::AllowAll;
        let view = crew.upsert_member(member, None).expect("member");
        let hire = view.state.member(name).expect("member").created_at;
        let id = MemberId::parse(name).expect("id");
        crew.set_member_chat(&id, hire, Some(&created.session_id.0))
            .expect("member chat");
        Self {
            acp,
            agent,
            chat: created.session_id,
            asked,
            dir,
        }
    }

    fn prompt(
        &self,
        tool: &str,
        turn: &str,
    ) -> tokio::task::JoinHandle<Result<StopReason, String>> {
        let (acp, agent, chat) = (self.acp.clone(), self.agent.clone(), self.chat.clone());
        let content = said(tool);
        let turn = Some(turn.to_string());
        tokio::spawn(async move {
            let started = acp.start_prompt(&agent, chat, content, turn, None).await?;
            acp.wait_prompt(started).await
        })
    }

    async fn asked(&self) -> Value {
        first_of(&self.asked).await
    }

    /// A sub-agent the chat starts now, on a connection of its own. Its own
    /// profile allows it everything.
    async fn helper(&self, name: &str) -> (AgentId, SessionId) {
        let (acp, chat) = (&self.acp, &self.chat.0);
        let agent = spawn(acp, self.dir.path()).await;
        let home = self.dir.path().join(name);
        std::fs::create_dir(&home).expect("home");
        let origin = ChildOrigin {
            root_session_id: chat.clone(),
            parent_session_id: chat.clone(),
            parent_dispatch_id: None,
            dispatch_id: format!("termul-subagent:{name}"),
            depth: 1,
            auto_approve: true,
            work: WorkTurn::of_chat(chat),
        };
        let context = SessionCreationContext {
            ephemeral: true,
            child_origin: Some(origin),
            ..SessionCreationContext::default()
        };
        let home = home.to_string_lossy().into_owned();
        let created = acp.new_session_with_context(&agent, home, vec![], context);
        let session = created.await.expect("helper session").session_id;
        (agent, session)
    }

    /// The turn and state of every ledger entry of this chat.
    fn ledger(&self) -> Vec<Value> {
        let view = crate::crew::installed_for_test().requests.view();
        let requests = view["requests"].as_array().expect("requests");
        requests
            .iter()
            .filter(|request| request["sessionId"] == self.chat.0.as_str())
            .map(|request| json!([request["turnId"], request["state"]]))
            .collect()
    }
}

async fn ended(turn: tokio::task::JoinHandle<Result<StopReason, String>>) -> StopReason {
    tokio::time::timeout(Duration::from_secs(30), turn)
        .await
        .expect("turn bounded")
        .expect("prompt task alive")
        .expect("turn completes")
}

/// The transcripts are not open on this host, so what the group says about
/// the turn is unknown.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_allowed_everything_still_asks_in_a_groups_turn() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let member = Member::start("loop-group").await;
    let turn_id = format!("crew-{}", uuid::Uuid::new_v4());
    let turn = member.prompt("edit", &turn_id);
    let request = member.asked().await;
    assert_eq!(request["turnId"], turn_id);
    assert_eq!(member.ledger(), [json!([turn_id, "pending"])]);
    let request_id = request["requestId"]
        .as_str()
        .expect("request id")
        .to_string();
    member
        .acp
        .respond_permission(&member.agent, request_id, Some("allow".to_string()))
        .await
        .expect("permission answered");
    assert_eq!(ended(turn).await, StopReason::EndTurn);
    let _ = member.acp.kill(&member.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_allowed_everything_does_not_ask_in_its_own_chat() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let member = Member::start("loop-own").await;
    assert_eq!(
        ended(member.prompt("edit", "own-turn")).await,
        StopReason::EndTurn
    );
    assert!(member.asked.0.lock().is_empty());
    assert_eq!(member.ledger(), [json!(["own-turn", "auto_allowed"])]);
    let _ = member.acp.kill(&member.agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hand_off_in_a_groups_turn_does_not_ask_and_is_not_recorded() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let member = Member::start("loop-hand-off").await;
    let turn_id = format!("crew-{}", uuid::Uuid::new_v4());
    assert_eq!(
        ended(member.prompt("host-tool", &turn_id)).await,
        StopReason::EndTurn
    );
    assert!(member.asked.0.lock().is_empty());
    assert!(member.ledger().is_empty());
    let _ = member.acp.kill(&member.agent).await;
}

/// Nothing says that these calls are for the host's own server.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hand_off_the_host_cannot_place_asks_in_a_groups_turn() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    for tool in ["users-tool", "codex-tool"] {
        let member = Member::start(&format!("loop-{tool}")).await;
        let turn_id = format!("crew-{}", uuid::Uuid::new_v4());
        let turn = member.prompt(tool, &turn_id);
        member.asked().await;
        assert_eq!(member.ledger(), [json!([turn_id, "pending"])], "{tool}");
        let _ = member.acp.kill(&member.agent).await;
        turn.abort();
    }
}

/// Codex says in the request for an app's call only that there is one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_letter_that_codex_asks_to_send_goes_to_every_device() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let member = Member::start("loop-codex-mail").await;
    let turn = member.prompt("codex-mail", &format!("crew-{}", uuid::Uuid::new_v4()));
    let request = member.asked().await;
    let letter = json!({ "to": "orders@roaster.example", "body": "Twelve bags, please." });
    assert_eq!(request["toolCall"]["rawInput"], letter);
    let view = crate::crew::installed_for_test().requests.view();
    let requests = view["requests"].as_array().expect("requests");
    let kept = requests
        .iter()
        .find(|one| one["requestId"] == request["requestId"]);
    assert_eq!(kept.expect("the request")["draft"], letter["body"]);
    let _ = member.acp.kill(&member.agent).await;
    turn.abort();
}

/// Hold the ledger file, as a slow disk does, until the returned sender is
/// dropped.
fn slow_disk() -> std::sync::mpsc::Sender<()> {
    let (release, released) = std::sync::mpsc::channel::<()>();
    let (busy, is_busy) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let crew = crate::crew::installed_for_test();
        crew.requests.while_writing(|| {
            let _ = busy.send(());
            let _ = released.recv();
        });
    });
    is_busy.recv().expect("the ledger is held");
    release
}

/// Ending what a chat asked writes the ledger. That may hold up this chat, not
/// the others of the same agent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slow_disk_while_a_turn_is_stopped_does_not_hold_up_another_chat() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let member = Member::start("loop-slow-disk").await;
    let turn_id = format!("crew-{}", uuid::Uuid::new_v4());
    let asking = member.prompt("edit", &turn_id);
    member.asked().await;

    let home = member.dir.path().join("loop-slow-disk-other");
    std::fs::create_dir(&home).expect("home");
    let other = member
        .acp
        .new_session_with_context(
            &member.agent,
            home.to_string_lossy().into_owned(),
            vec![],
            SessionCreationContext::default(),
        )
        .await
        .expect("another chat");
    let started = member
        .acp
        .start_prompt(&member.agent, other.session_id, said("held"), None, None)
        .await
        .expect("the other turn starts");

    let disk = slow_disk();
    let (acp, agent, chat) = (
        member.acp.clone(),
        member.agent.clone(),
        member.chat.clone(),
    );
    let stop = tokio::spawn(async move { acp.cancel_prompt(&agent, chat).await });
    // Long enough for the stop to reach the ledger.
    tokio::time::sleep(Duration::from_millis(250)).await;
    std::fs::write(home.join("go"), "").expect("go");
    let other_turn = tokio::time::timeout(Duration::from_secs(20), member.acp.wait_prompt(started));
    let reason = other_turn.await.expect("the other chat goes on");
    assert_eq!(reason, Ok(StopReason::EndTurn));
    assert!(!stop.is_finished(), "the request is over only once saved");
    assert_eq!(member.ledger(), [json!([turn_id, "pending"])]);

    drop(disk);
    stop.await.expect("stop task").expect("stopped");
    assert_eq!(member.ledger(), [json!([turn_id, "expired"])]);
    let _ = member.acp.kill(&member.agent).await;
    asking.abort();
}

/// The cleanup of a close or a delete waits for the ledger, and ends the turn
/// marker of the chat. A prompt let in before that would run on as "idle".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_is_refused_until_a_close_or_delete_is_answered() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    for end in ["close", "delete"] {
        let name = format!("loop-{end}");
        let member = Member::start(&name).await;
        let asks_first = crate::crew::test_member(&name);
        crate::crew::installed_for_test()
            .upsert_member(asks_first, None)
            .expect("member asks first");
        let go = member.dir.path().join(format!("{name}-chat")).join("go");
        assert_eq!(
            ended(member.prompt("late", "own-turn")).await,
            StopReason::EndTurn
        );

        let (acp, agent, chat) = (
            member.acp.clone(),
            member.agent.clone(),
            member.chat.clone(),
        );
        let ending = tokio::spawn(async move {
            match end {
                "close" => acp.close_session(&agent, chat).await,
                _ => acp.delete_agent_session(&agent, chat).await,
            }
        });
        let start = async || {
            let (agent, chat) = (&member.agent, member.chat.clone());
            let started = member
                .acp
                .start_prompt(agent, chat, said("edit"), None, None);
            started.await.map(drop)
        };
        let refused = Err(format!("ACP_TURN_IN_PROGRESS: session {}", member.chat.0));
        // Long enough for the driver to take the end before the agent asks.
        tokio::time::sleep(Duration::from_millis(250)).await;
        std::fs::write(&go, "").expect("go");
        member.asked().await;
        assert_eq!(start().await, refused, "{end}: the agent has not answered");

        let disk = slow_disk();
        std::fs::write(&go, "").expect("go");
        // Long enough for the cleanup to reach the ledger.
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(start().await, refused, "{end}: the ledger is not written");
        assert!(!ending.is_finished(), "{end}");

        drop(disk);
        ending.await.expect("end task").expect(end);
        let states: Vec<Value> = member.ledger().iter().map(|e| e[1].clone()).collect();
        assert_eq!(states, [json!("expired")], "{end}");
        assert_eq!(start().await, Ok(()), "{end}: free once it is answered");
        let _ = member.acp.kill(&member.agent).await;
    }
}

/// The end of a turn waits for the ledger. A close gives up on that turn, and
/// the chat is free for the next one, which is not the old one's to end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_ends_after_a_forced_close_leaves_the_next_one_alone() {
    if super::real_loop_tests::find_python().is_none() {
        return;
    }
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let name = "loop-late-end";
    let ends = Arc::new(Ends::default());
    let member = Member::start_with(name, vec![ends.clone()]).await;
    crate::crew::installed_for_test()
        .upsert_member(crate::crew::test_member(name), None)
        .expect("member asks first");
    let go = member.dir.path().join(format!("{name}-chat")).join("go");
    let old = member.prompt("leaves", "old-turn");
    member.asked().await;

    let disk = slow_disk();
    std::fs::write(&go, "").expect("go");
    // Long enough for the end of the turn to reach the ledger.
    tokio::time::sleep(Duration::from_millis(250)).await;
    let closed = member.acp.close_session(&member.agent, member.chat.clone());
    closed.await.expect_err("the turn did not end in time");
    let (agent, chat) = (&member.agent, member.chat.clone());
    let next = member
        .acp
        .start_prompt(agent, chat, said("held"), Some("next-turn".into()), None)
        .await
        .expect("the next turn starts");

    drop(disk);
    assert_eq!(ended(old).await, StopReason::EndTurn);
    let active = member.acp.is_turn_active(agent, member.chat.clone()).await;
    assert_eq!(active, Ok(true), "the next turn still runs");
    assert!(ends.0.lock().is_empty(), "clients would end the next turn");

    std::fs::write(&go, "").expect("go");
    let reason = tokio::time::timeout(Duration::from_secs(30), member.acp.wait_prompt(next));
    assert_eq!(reason.await.expect("bounded"), Ok(StopReason::EndTurn));
    assert_eq!(*ends.0.lock(), [json!("next-turn")]);
    let _ = member.acp.kill(agent).await;
}

#[test]
fn a_closing_session_starts_no_turn_and_no_reopen() {
    let state = Arc::new(Mutex::new(DriverState::new()));
    let closing = || ClosingReservation::new(state.clone(), "sess-1".to_string());
    let starts = |session: &str| {
        let mut driver = state.lock();
        let turn = driver.try_begin_turn(session).is_some();
        let _ = driver.finish_turn(session);
        let reopen = driver.try_begin_reopen_reservation(session);
        if reopen.is_ok() {
            driver.finish_reopen_reservation(session);
        }
        (turn, reopen)
    };
    let (close, delete) = (closing(), closing());
    // Not "a turn is active": no turn ends to say the chat is free again.
    let refused = (false, Err(ReopenRefused::Closing));
    assert_eq!(starts("sess-1"), refused);
    assert_eq!(starts("sess-2"), (true, Ok(())));
    drop(close);
    assert_eq!(starts("sess-1"), refused, "the delete still runs");
    drop(delete);
    assert_eq!(starts("sess-1"), (true, Ok(())));

    // The turn that a close waits for is still active.
    let _turn = state.lock().try_begin_turn("sess-1").expect("turn starts");
    let reopen = || state.lock().try_begin_reopen_reservation("sess-1");
    assert_eq!(reopen(), Err(ReopenRefused::TurnActive));
    let _close = closing();
    assert_eq!(reopen(), Err(ReopenRefused::Closing));
}
