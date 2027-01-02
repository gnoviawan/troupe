//! One-shot sessions against a mock that behaves like Codex ACP: it records
//! every mode switch, and ends its turn as cancelled when a tool is refused.

use std::collections::HashMap;

use agent_client_protocol::v1::schema::ToolKind;

use super::*;
use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};

const MOCK: &str = r#"
import json, os, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def update(body):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": body}})

def say(text):
    update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})

def ask(n):
    call = "call-%d" % n
    update({"sessionUpdate": "tool_call", "toolCallId": call, "title": "make deploy", "kind": "execute"})
    send({"jsonrpc": "2.0", "id": "p" + call, "method": "session/request_permission", "params": {
        "sessionId": "s1", "toolCall": {"toolCallId": call}, "options": [
            {"optionId": "allow_once", "name": "Yes", "kind": "allow_once"},
            {"optionId": "cancel", "name": "No, and tell Codex what to do differently", "kind": "reject_once"}]}})
    for line in sys.stdin:
        reply = json.loads(line)
        if reply.get("id") == "p" + call:
            return reply["result"]["outcome"].get("optionId")

switches, prompts, mode = [], 0, ""
for line in sys.stdin:
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}})
    elif method == "session/new":
        ids = os.environ.get("MOCK_MODES", "read-only,agent,agent-full-access").split(",")
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "s1", "modes": {
            "currentModeId": ids[0], "availableModes": [{"id": i, "name": i} for i in ids]}}})
    elif method == "session/set_mode":
        switches.append(msg["params"]["modeId"])
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/prompt":
        prompts += 1
        text = msg["params"]["prompt"][0]["text"]
        if prompts == 1:
            mode = text
        reason = "end_turn"
        if mode == "switches":
            say("switches=" + ",".join(switches))
        elif mode == "stubborn" or (mode == "once" and prompts == 1):
            if ask(prompts) == "cancel" or mode == "stubborn":
                reason = "cancelled"
        else:
            say(text)
        send({"jsonrpc": "2.0", "id": rid, "result": {"stopReason": reason}})
"#;

const TURN: Duration = Duration::from_secs(30);

struct Mock {
    manager: Arc<AcpManager>,
    dir: tempfile::TempDir,
    python: &'static str,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Mock {
    async fn new() -> Option<Self> {
        let Some(python) = find_python() else {
            if std::env::var(SKIP_ENV).as_deref() == Ok("1") {
                return None;
            }
            panic!("oneshot tests need `python3` on PATH, or {SKIP_ENV}=1 to skip");
        };
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("agent.py"), MOCK).unwrap();
        Some(Self {
            manager: Arc::new(AcpManager::new(vec![])),
            dir,
            python,
            _serial: serial,
        })
    }

    fn request(&self, config_id: Option<&str>, modes: &str) -> OneShotRequest {
        OneShotRequest {
            config: AgentConfig {
                config_id: config_id.map(str::to_string),
                name: "mock".to_string(),
                command: self.python.to_string(),
                args: vec![
                    "-u".to_string(),
                    self.dir
                        .path()
                        .join("agent.py")
                        .to_string_lossy()
                        .into_owned(),
                ],
                env: HashMap::from([("MOCK_MODES".to_string(), modes.to_string())]),
                allow_terminal: false,
            },
            cwd: self.dir.path().to_string_lossy().into_owned(),
            model: None,
            project_id: None,
            tools: ToolAllowlist::default(),
            mcp_servers: vec![],
            forbid_tools: false,
        }
    }

    async fn start(&self, request: OneShotRequest) -> OneShotSession {
        OneShotSession::start(&self.manager, request)
            .await
            .expect("one-shot session starts")
    }

    async fn switches(&self, request: OneShotRequest) -> String {
        let mut session = self.start(request).await;
        let text = session.prompt("switches", TURN).await.unwrap().text;
        session.dispose().await;
        text
    }
}

const CODEX: Option<&str> = Some("acp-registry:codex-acp");

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_is_switched_to_read_only_also_when_it_starts_there() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    for modes in ["read-only,agent,agent-full-access", "agent,read-only"] {
        assert_eq!(
            mock.switches(mock.request(CODEX, modes)).await,
            "switches=read-only",
            "{modes}"
        );
    }
    // A launch that names the adapter only in its arguments.
    let mut custom = mock.request(None, "read-only,agent");
    custom
        .config
        .args
        .push("@agentclientprotocol/codex-acp@2.18.0".into());
    assert_eq!(mock.switches(custom).await, "switches=read-only");
    // Other agents keep the mode they start in.
    assert_eq!(
        mock.switches(mock.request(None, "read-only,agent")).await,
        "switches="
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_cancelled_by_a_refused_tool_is_tried_once_more() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(mock.request(CODEX, "read-only")).await;
    let reply = session
        .prompt("once", TURN)
        .await
        .expect("the retry answers");
    assert!(reply.text.contains("refused"), "{}", reply.text);
    assert!(reply.text.contains("make deploy"), "{}", reply.text);
    assert!(reply.text.contains("execute"), "{}", reply.text);
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_refusal_fails_with_an_error_that_names_the_tool() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(mock.request(CODEX, "read-only")).await;
    let error = session
        .prompt("stubborn", TURN)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("refused") && error.contains("make deploy"),
        "{error}"
    );
    session.dispose().await;

    // A cancel after a tool the host allowed is no refusal.
    let mut request = mock.request(CODEX, "read-only");
    request.tools = ToolAllowlist::new([ToolKind::Execute]);
    let mut session = mock.start(request).await;
    assert_eq!(
        session.prompt("stubborn", TURN).await,
        Err(OneShotError::Cancelled)
    );
    session.dispose().await;
}
