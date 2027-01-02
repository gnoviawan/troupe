//! The approval policy of an orchestrated run holds for the native subagents
//! inside it. The mock adapter reports each answer as chat text.

use std::time::Duration;

use serde_json::Value;

use super::*;

const MOCK: &str = r#"
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def update(sid, body):
    send({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": sid, "update": body}})

def spawn(parent, child):
    update(parent, {"sessionUpdate": "subagent_update", "sessionId": child,
                    "title": child, "state": {"state": "running"}})

OPTIONS = [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]
# (session, call, kind on the update, kind on the request)
ASKS = [("run", "own", "edit", None), ("kid", "direct", None, "edit"),
        ("grandkid", "sparse", "execute", None), ("kid", "mode", "switch_mode", None)]
turn, at = None, 0

def ask():
    global turn
    if at == len(ASKS):
        send({"jsonrpc": "2.0", "id": turn, "result": {"stopReason": "end_turn"}})
        return
    sid, call, seen, given = ASKS[at]
    if seen:
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": call,
                     "title": call, "kind": seen, "status": "pending"})
    body = {"toolCallId": call}
    if given:
        body["kind"] = given
    send({"jsonrpc": "2.0", "id": 900 + at, "method": "session/request_permission",
          "params": {"sessionId": sid, "toolCall": body, "options": OPTIONS}})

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
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "run"}})
    elif method == "session/prompt":
        turn = rid
        spawn("run", "kid")
        spawn("kid", "grandkid")
        ask()
    elif method is None and rid == 900 + at:
        outcome = msg["result"]["outcome"]
        update("run", {"sessionUpdate": "agent_message_chunk", "content": {"type": "text",
            "text": "%s=%s" % (ASKS[at][1], outcome.get("optionId", outcome["outcome"]))}})
        at += 1
        ask()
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

/// The answers the mock heard, and the calls the user was asked about. The
/// user dismisses each.
async fn answers(auto_approve: bool) -> Option<(Vec<String>, Vec<String>)> {
    let Some(python) = super::real_loop_tests::find_python() else {
        assert_eq!(
            std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref(),
            Ok("1"),
            "child approval loop tests need python3 on PATH"
        );
        return None;
    };
    let root = tempfile::tempdir().expect("tempdir");
    let script = root.path().join("agent.py");
    std::fs::write(&script, MOCK).expect("script");
    let log = Arc::new(EventLog::default());
    let acp = Arc::new(AcpManager::new(vec![log.clone()]));
    let agent = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "mock".to_string(),
            command: python.to_string(),
            args: vec!["-u".to_string(), script.to_string_lossy().into_owned()],
            env: HashMap::new(),
            allow_terminal: false,
        })
        .await
        .expect("mock agent")
        .agent_id;
    let origin = ChildOrigin {
        root_session_id: "chat-root".to_string(),
        parent_session_id: "chat-root".to_string(),
        parent_dispatch_id: None,
        dispatch_id: "termul-subagent:sub-1".to_string(),
        depth: 1,
        auto_approve,
        work: Default::default(),
    };
    let session = acp
        .new_session_with_context(
            &agent,
            root.path().to_string_lossy().into_owned(),
            vec![],
            SessionCreationContext {
                ephemeral: true,
                child_origin: Some(origin),
                ..SessionCreationContext::default()
            },
        )
        .await
        .expect("run session")
        .session_id;
    let content = vec![ContentBlock::Text(
        agent_client_protocol::v1::schema::TextContent::new("go"),
    )];
    let started = acp
        .start_prompt(&agent, session, content, None, None)
        .await
        .expect("turn");
    let turn = acp.wait_prompt(started);
    tokio::pin!(turn);
    let mut asked = Vec::new();
    let mut seen = 0;
    let drive = async {
        loop {
            let events = log.0.lock().clone();
            for (kind, payload) in &events[seen..] {
                if kind == "acp:permission_request" {
                    assert!(
                        payload["subagentId"].is_null(),
                        "a run's requests end with its turn"
                    );
                    asked.push(
                        payload["toolCall"]["toolCallId"]
                            .as_str()
                            .unwrap()
                            .to_string(),
                    );
                    let id = payload["requestId"].as_str().unwrap().to_string();
                    acp.respond_permission(&agent, id, None)
                        .await
                        .expect("answer");
                }
            }
            seen = events.len();
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let stop = tokio::select! {
        stop = tokio::time::timeout(Duration::from_secs(30), &mut turn) => stop,
        () = drive => unreachable!(),
    };
    assert_eq!(stop.expect("turn ends"), Ok(StopReason::EndTurn));
    let _ = acp.kill(&agent).await;
    let said = log
        .0
        .lock()
        .iter()
        .filter(|(kind, _)| kind == "acp:message_chunk")
        .filter_map(|(_, payload)| payload["content"]["text"].as_str().map(str::to_string))
        .collect();
    Some((said, asked))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_children_of_an_auto_approved_run_are_auto_approved() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some((said, asked)) = answers(true).await else {
        return;
    };
    assert_eq!(
        said,
        [
            "own=allow",
            "direct=allow",
            "sparse=allow",
            "mode=cancelled"
        ]
    );
    assert_eq!(asked, ["mode"], "a mode switch still asks");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_children_of_a_run_that_asks_still_ask() {
    let _serial = super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
    let Some((_, asked)) = answers(false).await else {
        return;
    };
    assert_eq!(asked, ["own", "direct", "sparse", "mode"]);
}
