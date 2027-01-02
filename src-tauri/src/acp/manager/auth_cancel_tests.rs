//! Cancelling `authenticate` through the production driver and a scripted
//! agent that signs in the way codex-acp does.

use serde_json::json;

use super::*;

/// `chat-gpt` waits for a callback on its own loopback listener, which answers
/// 302 to `/success` and finishes only there. `chat-gpt-device-code` raises a
/// URL elicitation and waits. `deaf` ignores `$/cancel_request`. `gateway` is
/// offered only to a client that declares it as codex-acp wants.
const MOCK_AGENT: &str = r#"
import json, os, sys, threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from socketserver import TCPServer

class Server(HTTPServer):
    server_bind = TCPServer.server_bind

journal = os.environ["MOCK_JOURNAL"]
lock = threading.Lock()
waiting = {}

def send(obj):
    obj["jsonrpc"] = "2.0"
    with lock:
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()

def note(obj):
    with open(journal, "a") as f:
        f.write(json.dumps(obj) + "\n")

class Callback(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        if self.path.startswith("/auth/callback"):
            self.send_response(302)
            self.send_header("Location", "http://127.0.0.1:%d/success?id_token=t" % self.server.server_address[1])
        else:
            self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()
        if self.path.startswith("/success"):
            for rid in list(waiting):
                waiting.pop(rid)
                send({"id": rid, "result": {}})

server = Server(("127.0.0.1", 0), Callback)
threading.Thread(target=server.serve_forever, daemon=True).start()
note({"port": server.server_address[1]})

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    note(msg)
    if method == "initialize":
        methods = [{"id": m, "name": m} for m in ("chat-gpt", "chat-gpt-device-code", "deaf", "now")]
        auth = params.get("clientCapabilities", {}).get("auth", {})
        if (auth.get("_meta") or {}).get("gateway") is True:
            methods.append({"id": "gateway", "name": "Custom model gateway"})
        send({"id": rid, "result": {"protocolVersion": 1,
              "agentCapabilities": {"auth": {"logout": {}}}, "authMethods": methods}})
    elif method == "authenticate":
        how = params["methodId"]
        if how == "gateway":
            if params["_meta"]["gateway"]["baseUrl"] == os.environ.get("MOCK_REFUSE"):
                send({"id": rid, "error": {"code": -32602, "message": "bad gateway"}})
            else:
                send({"id": rid, "result": {}})
        elif how == "now":
            send({"id": rid, "result": {}})
        else:
            waiting[rid] = how
            if how == "chat-gpt-device-code":
                send({"id": "ask", "method": "elicitation/create", "params": {"mode": "url",
                      "requestId": rid, "elicitationId": "e1", "url": "https://auth.example.com/device",
                      "message": "Sign in and enter this code: ABCD-1234"}})
    elif method == "$/cancel_request":
        target = params["requestId"]
        if target in waiting and waiting[target] != "deaf":
            waiting.pop(target)
            send({"id": target, "error": {"code": -32800, "message": "Request cancelled"}})
    elif method is not None and rid is not None:
        send({"id": rid, "result": {}})
"#;

pub(crate) struct MockCodex {
    dir: tempfile::TempDir,
    python: &'static str,
}

impl MockCodex {
    pub(crate) fn new() -> Option<Self> {
        let Some(python) = super::super::real_loop_tests::find_python() else {
            if std::env::var(super::super::real_loop_tests::SKIP_ENV).as_deref() == Ok("1") {
                return None;
            }
            panic!("these tests need python3 on PATH");
        };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mock.py"), MOCK_AGENT).unwrap();
        Some(Self { dir, python })
    }

    pub(crate) fn config(&self, config_id: &str, env: &[(&str, &str)]) -> AgentConfig {
        let path = |name: &str| self.dir.path().join(name).to_string_lossy().into_owned();
        let mut vars: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        vars.insert("MOCK_JOURNAL".into(), path("journal"));
        AgentConfig {
            config_id: Some(config_id.to_string()),
            name: "mock-codex".to_string(),
            command: self.python.to_string(),
            args: vec!["-u".to_string(), path("mock.py")],
            env: vars,
            allow_terminal: false,
        }
    }

    pub(crate) async fn spawn(&self, acp: &AcpManager) -> AgentId {
        acp.spawn(self.config("acp-registry:codex-acp", &[]))
            .await
            .expect("the mock agent starts")
            .agent_id
    }

    fn journal(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("journal"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    pub(crate) fn received(&self, method: &str) -> Vec<Value> {
        self.journal()
            .into_iter()
            .filter(|frame| frame["method"] == method)
            .collect()
    }

    pub(crate) fn callback(&self) -> String {
        format!(
            "http://127.0.0.1:{}/auth/callback?code=c",
            self.journal()[0]["port"]
        )
    }

    pub(crate) async fn wait_for(&self, method: &str) -> Value {
        for _ in 0..500 {
            if let Some(frame) = self.received(method).pop() {
                return frame;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the agent never received {method}");
    }
}

fn start(
    acp: &Arc<AcpManager>,
    agent: &AgentId,
    method: &'static str,
) -> tokio::task::JoinHandle<Result<(), String>> {
    let (acp, agent) = (acp.clone(), agent.clone());
    tokio::spawn(async move { acp.authenticate(&agent, method.into(), None).await })
}

async fn finish(auth: tokio::task::JoinHandle<Result<(), String>>) -> Result<(), String> {
    tokio::time::timeout(Duration::from_secs(15), auth)
        .await
        .expect("authenticate settles")
        .unwrap()
}

#[derive(Default)]
struct Events(Mutex<Vec<(String, Value)>>);

impl EventSink for Events {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.0
            .lock()
            .push((event.type_.to_string(), event.payload.clone()));
    }
}

#[tokio::test]
async fn a_cancel_sends_cancel_request_and_frees_the_agent() {
    let Some(mock) = MockCodex::new() else { return };
    let events = Arc::new(Events::default());
    let acp = Arc::new(AcpManager::new(vec![events.clone()]));
    let agent = mock.spawn(&acp).await;
    assert!(!acp.cancel_authenticate(&agent), "nothing waits yet");

    let auth = start(&acp, &agent, "chat-gpt-device-code");
    let sent = mock.wait_for("authenticate").await;
    for _ in 0..500 {
        if events
            .0
            .lock()
            .iter()
            .any(|(k, _)| k == "acp:agent_sign_in_request")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(acp.cancel_authenticate(&agent));
    assert_eq!(finish(auth).await, Err(AUTH_CANCELLED.to_string()));
    assert_eq!(
        mock.received("$/cancel_request")[0]["params"],
        json!({ "requestId": sent["id"] })
    );
    assert!(events
        .0
        .lock()
        .iter()
        .any(|(k, _)| k == "acp:agent_sign_in_resolved"));

    assert!(
        !acp.cancel_authenticate(&agent),
        "a second cancel finds none"
    );
    assert_eq!(finish(start(&acp, &agent, "now")).await, Ok(()));
    assert!(!acp.cancel_authenticate(&AgentId("gone".into())));
    acp.kill(&agent).await.unwrap();
}

#[tokio::test]
async fn an_agent_that_ignores_the_cancel_does_not_hold_the_caller() {
    let Some(mock) = MockCodex::new() else { return };
    let acp = Arc::new(AcpManager::new(Vec::new()));
    let agent = mock.spawn(&acp).await;
    let auth = start(&acp, &agent, "deaf");
    mock.wait_for("authenticate").await;
    assert!(acp.cancel_authenticate(&agent));
    assert_eq!(finish(auth).await, Err(AUTH_CANCELLED.to_string()));
    acp.kill(&agent).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_sign_in_nobody_finishes_times_out() {
    let pending = PendingAuth {
        id: u64::MAX,
        agent_id: AgentId("a".into()),
        cancelled: CancellationToken::new(),
        limit: Some(CODEX_AUTH_LIMIT),
        answer: Box::pin(std::future::pending()),
    };
    let started = tokio::time::Instant::now();
    assert_eq!(pending.outcome(None).await, Err(AUTH_TIMED_OUT.to_string()));
    assert!(started.elapsed() >= CODEX_AUTH_LIMIT);
}

#[tokio::test]
async fn a_sign_in_that_finished_first_stays_signed_in() {
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let pending = PendingAuth {
        id: u64::MAX,
        agent_id: AgentId("a".into()),
        cancelled,
        limit: None,
        answer: Box::pin(async { Ok(()) }),
    };
    assert_eq!(pending.outcome(None).await, Ok(()));
}
