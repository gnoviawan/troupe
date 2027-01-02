//! Claude Agent ACP's session protocol through the production command loop: a
//! scripted agent (python3, stdio JSON-RPC) that answers as the adapter does
//! and writes down every request.

use serde_json::{json, Value};

use super::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
use super::*;
use crate::acp::oneshot::{OneShotRequest, OneShotSession};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnError, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

const MOCK: &str = r#"
import json, os, sys, time

env = os.environ.get
OFFERED = {"model": ["opus", "sonnet"], "effort": ["low", "high"],
           "mode": ["default", "plan", "auto", "bypassPermissions"]}
CATEGORY = {"model": "model", "effort": "thought_level", "mode": "mode"}
now = {}
running = None

def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def reply(rid, result):
    send({"id": rid, "result": result})

def fail(rid, code, message, data=None):
    error = {"code": code, "message": message}
    if data: error["data"] = data
    send({"id": rid, "error": error})

def update(body):
    send({"method": "session/update", "params": {"sessionId": "s1", "update": body}})

def options():
    return [{"id": k, "name": k, "category": CATEGORY[k], "type": "select", "currentValue": now[k],
             "options": [{"value": v, "name": v} for v in OFFERED[k]]} for k in OFFERED]

def modes():
    return {"currentModeId": now["mode"],
            "availableModes": [{"id": v, "name": v} for v in OFFERED["mode"]]}

def setup(rid, params):
    initial = params.get("configOptions") or []
    if initial and env("MOCK_REFUSE_INITIAL"):
        return fail(rid, -32602, "no initial options")
    now.update({"model": "opus", "effort": "low", "mode": "auto"})
    for entry in initial:
        if entry["configId"] != env("MOCK_SKIP") and entry["value"] in OFFERED.get(entry["configId"], []):
            now[entry["configId"]] = entry["value"]
    reply(rid, {"sessionId": "s1", "modes": modes(), "configOptions": options()})
    update({"sessionUpdate": "available_commands_update", "availableCommands": [
        {"name": "review", "description": "Review"},
        {"name": "plugin", "description": "Manage Claude Code plugins and marketplaces"}]})

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    with open(env("MOCK_JOURNAL"), "a") as f:
        f.write(json.dumps({"method": method, "params": params}) + "\n")
    if method == "initialize":
        caps = {"resume": {}, "close": {}, "systemPrompt": {}}
        if env("MOCK_OPTIONS"): caps["options"] = {}
        reply(rid, {"protocolVersion": 1, "authMethods": [],
                    "agentInfo": {"name": env("MOCK_NAME"), "version": "0.120.1"},
                    "agentCapabilities": {"loadSession": True, "sessionCapabilities": caps},
                    "_meta": {"steering": {"supported": True}}})
    elif method in ("session/new", "session/resume", "session/load"):
        setup(rid, params)
    elif method == "session/close":
        reply(rid, {})
    elif method == "session/set_mode":
        now["mode"] = params["modeId"]
        reply(rid, {})
    elif method == "session/set_config_option":
        now[params["configId"]] = params["value"]
        reply(rid, {"configOptions": options()})
    elif method == "_session/steering":
        asked = ((params.get("_meta") or {}).get("steering") or {}).get("idleBehavior")
        if env("MOCK_LEGACY"):
            reply(rid, {"outcome": "startedNewTurn"})
        elif asked == "promptRequired":
            reply(rid, {"outcome": "promptRequired", "reason": "noRunningTurn"})
        else:
            reply(rid, {"outcome": "startedNewTurn"})
        reply(running, {"stopReason": "end_turn"})
    elif method == "session/prompt":
        text = params["prompt"][0].get("text", "")
        if text == "gone":
            fail(rid, -32002, "Resource not found", {"sessionId": "s1"})
        elif text == "die":
            fail(rid, -32603, "Internal error: The Claude Agent process exited unexpectedly. Please start a new session.")
        elif text == "fail":
            fail(rid, -32603, "Internal error: boom")
        elif text == "wait":
            running = rid
        else:
            reply(rid, {"stopReason": "end_turn"})
"#;

const CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";

#[derive(Default)]
struct Seen(Mutex<Vec<(String, Value)>>);

impl EventSink for Seen {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.0
            .lock()
            .push((event.type_.to_string(), event.payload.clone()));
    }
}

struct Rig {
    dir: tempfile::TempDir,
    python: &'static str,
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    store: Arc<SessionPersistence>,
    seen: Arc<Seen>,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

fn texts(all: &[&str]) -> Vec<ContentBlock> {
    let blocks: Vec<Value> = all
        .iter()
        .map(|t| json!({"type": "text", "text": t}))
        .collect();
    serde_json::from_value(json!(blocks)).unwrap()
}

impl Rig {
    async fn new() -> Option<Self> {
        let Some(python) = find_python() else {
            assert_eq!(
                std::env::var(SKIP_ENV).as_deref(),
                Ok("1"),
                "python3 is needed"
            );
            return None;
        };
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("agent.py"), MOCK).unwrap();
        let store = SessionPersistence::open(dir.path().join("sessions"))
            .await
            .unwrap();
        let relay = Arc::new(WsRelaySink::with_persistence(64, store.clone()));
        let seen = Arc::new(Seen::default());
        let acp = AcpManager::with_persistence(vec![relay.clone(), seen.clone()], store.clone());
        Some(Self {
            dir,
            python,
            acp: Arc::new(acp),
            relay,
            store,
            seen,
            _serial: serial,
        })
    }

    fn cwd(&self) -> String {
        self.dir.path().to_string_lossy().into_owned()
    }

    fn config(&self, name: &str, env: &[&str]) -> AgentConfig {
        let path = |file: &str| self.dir.path().join(file).to_string_lossy().into_owned();
        let mut vars: HashMap<String, String> = env
            .iter()
            .map(|key| (key.to_string(), "1".to_string()))
            .collect();
        vars.insert("MOCK_JOURNAL".into(), path("journal"));
        vars.insert("MOCK_NAME".into(), name.into());
        if env.contains(&"MOCK_SKIP") {
            vars.insert("MOCK_SKIP".into(), "effort".into());
        }
        AgentConfig {
            config_id: None,
            name: "mock".into(),
            command: self.python.into(),
            args: vec!["-u".into(), path("agent.py")],
            env: vars,
            allow_terminal: false,
        }
    }

    async fn open(&self, name: &str, env: &[&str]) -> (AgentId, SessionId) {
        self.open_with(self.config(name, env)).await
    }

    async fn open_with(&self, config: AgentConfig) -> (AgentId, SessionId) {
        let agent = self.acp.spawn(config).await.unwrap().agent_id;
        let chat = self
            .acp
            .new_session(&agent, self.cwd(), vec![])
            .await
            .unwrap();
        (agent, chat.session_id)
    }

    fn sent(&self, method: &str) -> Vec<Value> {
        let journal = std::fs::read_to_string(self.dir.path().join("journal")).unwrap();
        journal
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|entry| entry["method"] == method)
            .map(|entry| entry["params"].clone())
            .collect()
    }

    fn request(agent: &AgentId, chat: &SessionId, content: Vec<ContentBlock>) -> PromptTurnRequest {
        PromptTurnRequest {
            agent_id: agent.clone(),
            session_id: chat.clone(),
            record_content: content.clone(),
            content,
            turn_id: Some(uuid::Uuid::new_v4().to_string()),
            origin: TurnOrigin::User,
        }
    }

    async fn prompt(&self, agent: &AgentId, chat: &SessionId, all: &[&str]) -> Result<(), String> {
        let request = Self::request(agent, chat, texts(all));
        run_prompt_turn(&self.acp, &self.relay, request)
            .await
            .map(|_| ())
            .map_err(PromptTurnError::into_message)
    }

    async fn steer(&self, agent: &AgentId, chat: &SessionId) -> Result<SteerResult, String> {
        let started = self
            .acp
            .start_prompt(agent, chat.clone(), texts(&["wait"]), None, None)
            .await
            .unwrap();
        let steered = self
            .acp
            .steer_prompt(agent, chat.clone(), None, texts(&["more"]))
            .await;
        let _ = self.acp.wait_prompt(started).await;
        steered
    }

    async fn resume(&self, agent: &AgentId, chat: &SessionId) -> SessionReopenOutcome {
        self.acp
            .resume_session(agent, chat.clone(), self.cwd(), vec![], None)
            .await
            .unwrap()
    }

    async fn close(&self, agent: &AgentId, chat: &SessionId) {
        self.acp.close_session(agent, chat.clone()).await.unwrap();
    }

    async fn set(&self, agent: &AgentId, chat: &SessionId, id: &str, value: &str) {
        let value = ConfigOptionValue::Text(value.into());
        self.acp
            .set_config_option(agent, chat.clone(), id.into(), value)
            .await
            .unwrap();
    }

    fn events(&self, kind: &str) -> usize {
        self.seen
            .0
            .lock()
            .iter()
            .filter(|(seen, _)| seen == kind)
            .count()
    }
}

fn value_of(outcome: &SessionReopenOutcome, id: &str) -> Value {
    let options = json!(outcome.config_options);
    let found = options.as_array().unwrap().iter().find(|o| o["id"] == id);
    found.unwrap()["currentValue"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_steer_to_claude_is_left_to_the_host() {
    let Some(rig) = Rig::new().await else { return };
    let (agent, chat) = rig.open(CLAUDE, &[]).await;
    let steered = rig.steer(&agent, &chat).await;
    assert_eq!(
        steered,
        Ok(SteerResult::PromptRequired {
            reason: Some("noRunningTurn".into())
        })
    );
    let sent = rig.sent("_session/steering");
    assert_eq!(
        sent[0]["_meta"],
        json!({"steering": {"idleBehavior": "promptRequired"}})
    );
    let _ = rig.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steer_an_older_claude_ran_itself_counts_as_taken() {
    let Some(rig) = Rig::new().await else { return };
    let (agent, chat) = rig.open(CLAUDE, &["MOCK_LEGACY"]).await;
    let steered = rig.steer(&agent, &chat).await;
    assert_eq!(steered, Ok(SteerResult::Injected { turn_id: None }));
    let _ = rig.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_agents_steer_is_unchanged() {
    let Some(rig) = Rig::new().await else { return };
    let (agent, chat) = rig.open("other", &[]).await;
    assert!(rig.steer(&agent, &chat).await.is_err());
    assert!(rig.sent("_session/steering")[0].get("_meta").is_none());
    let _ = rig.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claude_gets_a_command_last_and_the_transcript_keeps_the_order() {
    let Some(rig) = Rig::new().await else { return };
    let (agent, chat) = rig.open(CLAUDE, &[]).await;
    rig.prompt(&agent, &chat, &["/review this", "role"])
        .await
        .unwrap();
    rig.prompt(&agent, &chat, &["/plugin", "role"])
        .await
        .unwrap();
    let sent = rig.sent("session/prompt");
    assert_eq!(sent[0]["prompt"], json!(texts(&["role", "/review this"])));
    assert_eq!(sent[1]["prompt"], json!(texts(&["/plugin"])));
    rig.store.flush_session(&chat.0).await.unwrap();
    let records = rig.store.replay_after(&chat.0, 0).unwrap();
    let recorded = records.iter().find(|r| r.type_ == "user_prompt").unwrap();
    assert_eq!(
        recorded.payload["content"],
        json!(texts(&["/review this", "role"]))
    );
    let _ = rig.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_claude_lost_is_released_and_resumes() {
    let Some(rig) = Rig::new().await else { return };
    let (agent, chat) = rig.open(CLAUDE, &[]).await;
    rig.prompt(&agent, &chat, &["hello"]).await.unwrap();

    assert!(rig.prompt(&agent, &chat, &["fail"]).await.is_err());
    assert_eq!(rig.acp.owns_session(&agent, chat.clone()).await, Ok(true));

    let error = rig.prompt(&agent, &chat, &["gone"]).await.unwrap_err();
    assert_eq!(rig.acp.owns_session(&agent, chat.clone()).await, Ok(false));
    assert!(error.starts_with("ACP_SESSION_LOST: "), "{error}");
    assert_eq!(rig.events(events::EVENT_SESSION_CLOSED), 1);
    assert!(
        rig.acp.launch_recipe(&chat).is_some(),
        "the host can reopen it"
    );

    rig.resume(&agent, &chat).await;
    assert_eq!(
        rig.sent("session/resume").len(),
        1,
        "the reopen reaches the agent"
    );
    rig.prompt(&agent, &chat, &["again"]).await.unwrap();

    // The process died during the turn: released, but not to be sent again.
    let error = rig.prompt(&agent, &chat, &["die"]).await.unwrap_err();
    assert!(!error.starts_with("ACP_SESSION_LOST"), "{error}");
    assert_eq!(rig.acp.owns_session(&agent, chat.clone()).await, Ok(false));
    assert_eq!(rig.events(events::EVENT_SESSION_CLOSED), 2);
    let _ = rig.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_agents_missing_resource_keeps_its_session() {
    let Some(rig) = Rig::new().await else { return };
    let (agent, chat) = rig.open("other", &[]).await;
    assert!(rig.prompt(&agent, &chat, &["gone"]).await.is_err());
    assert_eq!(rig.acp.owns_session(&agent, chat.clone()).await, Ok(true));
    let _ = rig.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopened_chat_gets_its_stricter_mode_back_and_no_looser_one() {
    let Some(rig) = Rig::new().await else { return };
    let mut config = rig.config(CLAUDE, &[]);
    config.config_id = Some("acp-registry:claude-acp".into());
    let (agent, chat) = rig.open_with(config).await;
    rig.acp
        .set_mode(&agent, chat.clone(), "default".into())
        .await
        .unwrap();
    rig.close(&agent, &chat).await;
    let outcome = rig.resume(&agent, &chat).await;
    assert_eq!(json!(outcome.modes)["currentModeId"], "default");
    assert_eq!(value_of(&outcome, "mode"), "default");
    assert_eq!(
        json!(outcome.modes)["_meta"]["troupe/keepMode"]["mode"],
        "default"
    );
    assert_eq!(rig.sent("session/set_mode").len(), 2);

    rig.acp
        .set_mode(&agent, chat.clone(), "bypassPermissions".into())
        .await
        .unwrap();
    rig.close(&agent, &chat).await;
    let outcome = rig
        .acp
        .load_session(&agent, chat.clone(), rig.cwd(), vec![], None)
        .await
        .unwrap();
    assert_eq!(json!(outcome.modes)["currentModeId"], "auto");
    assert_eq!(rig.sent("session/set_mode").len(), 3, "no switch back");
    let _ = rig.acp.kill(&agent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopen_sends_saved_options_with_the_request() {
    let Some(rig) = Rig::new().await else { return };
    let (agent, chat) = rig.open(CLAUDE, &["MOCK_OPTIONS"]).await;
    rig.set(&agent, &chat, "model", "sonnet").await;
    rig.set(&agent, &chat, "effort", "high").await;
    rig.close(&agent, &chat).await;
    let outcome = rig.resume(&agent, &chat).await;
    assert_eq!(
        rig.sent("session/resume")[0]["configOptions"],
        json!([{"configId": "model", "value": "sonnet"}, {"configId": "effort", "value": "high"}])
    );
    assert_eq!(value_of(&outcome, "effort"), "high");
    assert_eq!(
        rig.sent("session/set_config_option").len(),
        2,
        "nothing left to set"
    );

    // What the agent skipped is set afterwards.
    rig.close(&agent, &chat).await;
    let other = rig
        .acp
        .spawn(rig.config(CLAUDE, &["MOCK_OPTIONS", "MOCK_SKIP"]))
        .await;
    let other = other.unwrap().agent_id;
    let outcome = rig
        .acp
        .load_session(&other, chat.clone(), rig.cwd(), vec![], None)
        .await
        .unwrap();
    assert_eq!(value_of(&outcome, "effort"), "high");
    let set = rig.sent("session/set_config_option");
    assert_eq!(set.len(), 3);
    assert_eq!(set[2]["configId"], "effort");

    // An agent that refuses them opens the chat without.
    rig.close(&other, &chat).await;
    let third = rig.config(CLAUDE, &["MOCK_OPTIONS", "MOCK_REFUSE_INITIAL"]);
    let third = rig.acp.spawn(third).await.unwrap().agent_id;
    let outcome = rig.resume(&third, &chat).await;
    assert_eq!(value_of(&outcome, "model"), "sonnet");
    for agent in [agent, other, third] {
        let _ = rig.acp.kill(&agent).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_shot_opens_with_its_model_and_mode() {
    let Some(rig) = Rig::new().await else { return };
    let request = OneShotRequest {
        config: rig.config(CLAUDE, &["MOCK_OPTIONS"]),
        cwd: rig.cwd(),
        model: Some("sonnet".into()),
        project_id: None,
        tools: Default::default(),
        mcp_servers: vec![],
        forbid_tools: false,
    };
    let session = OneShotSession::start(&rig.acp, request).await.unwrap();
    assert_eq!(
        rig.sent("session/new")[0]["configOptions"],
        json!([{"configId": "model", "value": "sonnet"}, {"configId": "mode", "value": "default"}])
    );
    // The mode is set again: what the agent answers to that is what counts.
    let modes = rig.sent("session/set_mode");
    assert!(!modes.is_empty() && modes.iter().all(|sent| sent["modeId"] == "default"), "{modes:?}");
    assert!(rig.sent("session/set_config_option").is_empty());
    session.dispose().await;
}
