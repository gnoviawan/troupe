//! A crew member's permission requests through the production driver: which
//! turn the ledger says raised one, that a turn for a group which asks takes
//! the member's `AllowAll` away, and that the host's own tools never ask.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::*;
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::MemberId;
use crate::web::sink::{AcpEvent, EventSink};

/// Asks for one tool per prompt, the one the prompt names, and ends the turn
/// with `end_turn` when it was allowed.
const MOCK_MEMBER: &str = r#"
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

calls = {
    "edit": {"kind": "edit", "title": "Edit notes", "rawInput": {"file_path": "notes.md"},
             "_meta": {"claudeCode": {"toolName": "Edit"}}},
    "host-tool": {"kind": "execute", "title": "mcp.troupe.crew_hand_off",
                  "rawInput": {"server": "troupe", "tool": "crew_hand_off", "arguments": {}},
                  "_meta": {"is_mcp_tool_call": True}},
}
pending_prompt = None
count = 0
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": msg["params"]["cwd"].rsplit("/", 1)[-1]}})
    elif method == "session/prompt":
        session = msg["params"]["sessionId"]
        count += 1
        call = calls[msg["params"]["prompt"][0]["text"]]
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update":
              dict(call, sessionUpdate="tool_call", toolCallId="call-%d" % count, status="pending")}})
        send({"jsonrpc": "2.0", "id": 900 + count, "method": "session/request_permission",
              "params": {"sessionId": session,
                         "toolCall": {"toolCallId": "call-%d" % count, "kind": call["kind"]},
                         "options": [{"optionId": "allow", "name": "Allow",
                                      "kind": "allow_once"}]}})
        pending_prompt = rid
    elif "result" in msg and rid == 900 + count:
        outcome = msg["result"].get("outcome", {})
        reason = "end_turn" if outcome.get("optionId") == "allow" else "refusal"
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

struct Member {
    acp: Arc<AcpManager>,
    agent: AgentId,
    chat: SessionId,
    asked: Arc<Asked>,
    _dir: tempfile::TempDir,
}

impl Member {
    /// A member that is allowed everything, with its home chat on a real
    /// connection.
    async fn start(name: &str) -> Self {
        let python = super::real_loop_tests::find_python().expect("python3 on PATH");
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("agent.py");
        std::fs::write(&script, MOCK_MEMBER).expect("script");
        let home = dir.path().join(format!("{name}-chat"));
        std::fs::create_dir(&home).expect("home");
        let asked = Arc::new(Asked::default());
        let acp = Arc::new(AcpManager::new(vec![asked.clone()]));
        let spawned = acp
            .spawn(AgentConfig {
                config_id: None,
                name: "mock".to_string(),
                command: python.to_string(),
                args: vec!["-u".to_string(), script.to_string_lossy().into_owned()],
                env: HashMap::new(),
                allow_terminal: false,
            })
            .await
            .expect("mock agent");
        let created = acp
            .new_session_with_context(
                &spawned.agent_id,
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
            agent: spawned.agent_id,
            chat: created.session_id,
            asked,
            _dir: dir,
        }
    }

    fn prompt(
        &self,
        tool: &str,
        turn: &str,
    ) -> tokio::task::JoinHandle<Result<StopReason, String>> {
        let (acp, agent, chat) = (self.acp.clone(), self.agent.clone(), self.chat.clone());
        let content = vec![ContentBlock::Text(
            agent_client_protocol::schema::v1::TextContent::new(tool),
        )];
        let turn = Some(turn.to_string());
        tokio::spawn(async move {
            let started = acp.start_prompt(&agent, chat, content, turn, None).await?;
            acp.wait_prompt(started).await
        })
    }

    async fn asked(&self) -> Value {
        for _ in 0..2000 {
            if let Some(request) = self.asked.0.lock().first() {
                return request.clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("the member did not ask");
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
