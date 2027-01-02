//! OpenCode safety through the production connection, against a scripted
//! agent that takes its modes from `OPENCODE_CONFIG_CONTENT`.

use std::time::Duration;

use agent_client_protocol::v1::schema::{TextContent, ToolKind};
use serde_json::json;

use super::*;
use crate::acp::oneshot::{OneShotError, OneShotRequest, OneShotSession};
use crate::acp::orchestrator::{hold_opencode, SubagentApprovals, SubagentProfile};

pub(crate) const MOCK: &str = r#"
import json, os, sys
cfg = json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT") or "{}")
off = os.environ.get("OPENCODE_CONFIG_PROJECT_DISABLE") == "1"
ids = ["build", "plan"] + ([] if os.environ.get("MOCK_IGNORE") else list(cfg.get("agents", {})))
mode = cfg.get("default_agent", "build")
if mode not in ids: mode = "build"
caps, n = {}, 0
def send(o):
    o["jsonrpc"] = "2.0"; sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
def opts():
    return [{"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": mode,
             "options": [{"value": i, "name": i} for i in ids]}]
def state():
    s = {"configOptions": opts()}
    if os.environ.get("MOCK_VERSION", "2.7.0") != "2.6.0":
        s["modes"] = {"currentModeId": mode, "availableModes": [{"id": i, "name": i} for i in ids]}
    return s
def say(sid, t):
    send({"method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}}}})
def ask(method, params):
    send({"id": 900, "method": method, "params": params})
    return json.loads(sys.stdin.readline()).get("result")
def perm(sid, name, kind, inp):
    r = ask("session/request_permission", {"sessionId": sid, "toolCall": {"toolCallId": "t" + name, "name": name, "title": "x", "kind": kind, "status": "pending", "rawInput": inp, "locations": []},
        "options": [{"optionId": "once", "kind": "allow_once", "name": "Allow once"}, {"optionId": "reject", "kind": "reject_once", "name": "Reject"}]})
    return r["outcome"].get("optionId", "cancelled")
FORM = {"type": "object", "required": [], "properties": {
    "q0": {"type": "string", "title": "Pick", "description": "Which one?", "oneOf": [{"const": "A", "title": "A", "description": "a"}, {"const": "B", "title": "B", "description": "b"}]},
    "q0_custom": {"type": "string", "title": "Pick (other)", "description": "Type your own answer"}}}
for line in sys.stdin:
    m = json.loads(line); method, rid, p = m.get("method"), m.get("id"), m.get("params") or {}
    if method == "initialize":
        caps = p.get("clientCapabilities", {})
        send({"id": rid, "result": {"protocolVersion": 1, "authMethods": [], "agentInfo": {"name": "OpenCode", "version": os.environ.get("MOCK_VERSION", "2.7.0")},
              "agentCapabilities": {"loadSession": True, "sessionCapabilities": {"close": {}, "resume": {}}}}})
    elif method == "session/new":
        n += 1
        send({"id": rid, "result": dict(state(), sessionId="ses_%d_%d" % (os.getpid(), n))})
    elif method in ("session/load", "session/resume"):
        mode = "build"; send({"id": rid, "result": state()})
    elif method == "session/set_mode":
        mode = p["modeId"]; send({"id": rid, "result": {}})
    elif method == "session/set_config_option":
        if p["value"] not in ids: send({"id": rid, "error": {"code": -32602, "message": "no such mode"}})
        else: mode = p["value"]; send({"id": rid, "result": {"configOptions": opts()}})
    elif method == "session/prompt":
        sid = p["sessionId"]; text = " ".join(b.get("text", "") for b in p["prompt"])
        if text.startswith("mode"):
            say(sid, "mode=" + mode)
        elif "STATE" in text:
            say(sid, json.dumps({"mode": mode, "off": off, "forms": "elicitation" in caps, "rules": cfg.get("agents", {}).get(mode, {}).get("permissions", [])}))
        elif "PERMS" in text:
            say(sid, ",".join([perm(sid, "grep", "search", {"pattern": "x"}), perm(sid, "read", "read", {"path": "~/x"}), perm(sid, "subagent", "think", {"agent": "general"})]))
        elif "ASK" in text:
            say(sid, json.dumps(ask("elicitation/create", {"mode": "form", "sessionId": sid, "message": "Questions", "requestedSchema": FORM})))
        send({"id": rid, "result": {"stopReason": "end_turn"}})
    elif rid is not None and method:
        send({"id": rid, "result": {}})
"#;

#[derive(Default)]
struct Log(Mutex<Vec<(String, Value)>>);

impl EventSink for Log {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        self.0.lock().push((event.type_.to_string(), event.payload.clone()));
    }
}

impl Log {
    fn of(&self, kind: &str) -> Vec<Value> {
        self.0.lock().iter().filter(|(k, _)| k == kind).map(|(_, v)| v.clone()).collect()
    }
    fn said(&self) -> Value {
        let said = self.of("acp:message_chunk");
        serde_json::from_str(said.last().expect("a reply")["content"]["text"].as_str().unwrap()).unwrap()
    }
}

struct Bench {
    dir: tempfile::TempDir,
    acp: Arc<AcpManager>,
    log: Arc<Log>,
    config: AgentConfig,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Bench {
    async fn new(env: &[(&str, &str)]) -> Option<Self> {
        let Some(python) = super::super::real_loop_tests::find_python() else {
            assert_eq!(std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref(), Ok("1"), "needs python3");
            return None;
        };
        let serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
        std::fs::write(at("mock.py"), MOCK).unwrap();
        std::fs::create_dir_all(at("work")).unwrap();
        std::fs::create_dir_all(at("home")).unwrap();
        let mut vars: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        vars.insert("HOME".into(), at("home"));
        vars.insert("USERPROFILE".into(), at("home"));
        vars.insert("XDG_CONFIG_HOME".into(), at("home/.config"));
        let log = Arc::new(Log::default());
        let config = AgentConfig {
            config_id: Some("acp-registry:opencode".into()),
            name: "OpenCode".into(),
            command: python.into(),
            args: vec!["-u".into(), at("mock.py")],
            env: vars,
            allow_terminal: false,
        };
        Some(Self { dir, acp: Arc::new(AcpManager::new(vec![log.clone()])), log, config, _serial: serial })
    }

    fn cwd(&self) -> String {
        self.dir.path().join("work").to_string_lossy().into_owned()
    }

    async fn oneshot(&self, kinds: &[ToolKind]) -> Result<OneShotSession, OneShotError> {
        OneShotSession::start(&self.acp, OneShotRequest {
            config: self.config.clone(),
            cwd: self.cwd(),
            model: None,
            project_id: None,
            tools: ToolAllowlist::new(kinds.iter().copied()),
            mcp_servers: vec![],
            forbid_tools: false,
        })
        .await
    }

    async fn open(&self, agent: &AgentId, context: SessionCreationContext) -> NewSessionOutcome {
        self.acp.new_session_with_context(agent, self.cwd(), vec![], context).await.unwrap()
    }

    async fn turn(&self, agent: &AgentId, session: &SessionId, text: &str) {
        let blocks = vec![ContentBlock::Text(TextContent::new(text))];
        let started = self.acp.start_prompt(agent, session.clone(), blocks, None, None).await.unwrap();
        tokio::time::timeout(Duration::from_secs(20), self.acp.wait_prompt(started)).await.unwrap().unwrap();
    }

    async fn child(&self, auto_approve: bool) -> (AgentId, SessionId) {
        let spawned = self.acp
            .spawn_private(self.config.clone(), None, &crate::acp::claude_agent::LaunchChat::None, vec![self.log.clone()], SubagentSessions::Orchestrated)
            .await
            .unwrap();
        let created = self.open(&spawned.agent_id, SessionCreationContext {
            ephemeral: true,
            child_origin: Some(origin(auto_approve)),
            ..Default::default()
        }).await;
        (spawned.agent_id, created.session_id)
    }
}

fn origin(auto_approve: bool) -> ChildOrigin {
    ChildOrigin {
        root_session_id: "root".into(),
        parent_session_id: "root".into(),
        parent_dispatch_id: None,
        dispatch_id: "termul-subagent:r1".into(),
        depth: 1,
        auto_approve,
        work: Default::default(),
    }
}

/// The work of a group that has its members ask first.
fn of_a_group() -> crate::acp::work_turn::WorkTurn {
    crate::acp::work_turn::WorkTurn::new(Some("crew-lost".into()))
}

async fn reply(run: &mut OneShotSession, text: &str) -> String {
    run.prompt(text, Duration::from_secs(20)).await.unwrap().text
}

fn offered(created: &NewSessionOutcome) -> Vec<String> {
    let options = json!(created.config_options);
    options[0]["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap().to_string()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_headless_run_gets_its_own_limited_agent() {
    for version in ["2.7.0", "2.6.0"] {
        let Some(b) = Bench::new(&[("MOCK_VERSION", version)]).await else { return };
        let mut run = b.oneshot(&[ToolKind::Read, ToolKind::Search, ToolKind::Think]).await.unwrap();
        let state: Value = serde_json::from_str(&reply(&mut run, "STATE").await).unwrap();
        assert_eq!(state["mode"], "troupe-run");
        assert_eq!(state["off"], true);
        assert_eq!(state["forms"], false);
        assert_eq!(state["rules"][0], json!({ "action": "*", "resource": "*", "effect": "deny" }));
        assert_eq!(reply(&mut run, "PERMS").await, "once,reject,reject");
        let asked: Value = serde_json::from_str(&reply(&mut run, "ASK").await).unwrap();
        assert_eq!(asked["action"], "accept");
        run.dispose().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_headless_run_without_its_agent_is_refused() {
    for env in [("MOCK_VERSION", "1.19.6"), ("MOCK_VERSION", "2.3.0"), ("MOCK_VERSION", "dev"), ("MOCK_IGNORE", "1")] {
        let Some(b) = Bench::new(&[env]).await else { return };
        assert!(matches!(b.oneshot(&[]).await, Err(OneShotError::Spawn(_))), "{env:?}");
    }
    // Known only by the name it gives.
    let Some(mut b) = Bench::new(&[]).await else { return };
    b.config.config_id = Some("custom-safety-wrapper".into());
    assert!(matches!(b.oneshot(&[]).await, Err(OneShotError::Spawn(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn helpers_get_no_tools_and_chats_get_the_asking_mode() {
    let Some(b) = Bench::new(&[]).await else { return };
    std::fs::write(b.dir.path().join("work/opencode.json"), "{}").unwrap();
    let agent = b.acp.spawn(b.config.clone()).await.unwrap().agent_id;
    let helper = b.open(&agent, SessionCreationContext { ephemeral: true, ..Default::default() }).await;
    assert_eq!(offered(&helper), ["build", "plan", "troupe-ask"]);
    b.turn(&agent, &helper.session_id, "STATE").await;
    assert_eq!((b.log.said()["mode"].clone(), b.log.said()["off"].clone()), (json!("troupe-helper"), json!(true)));
    b.acp.kill(&agent).await.unwrap();

    let agent = b.acp.spawn(b.config.clone()).await.unwrap().agent_id;
    let warm = b.open(&agent, SessionCreationContext { ephemeral: true, promotable: true, ..Default::default() }).await;
    assert_eq!(offered(&warm), ["build", "plan", "troupe-ask"]);
    assert_eq!(b.acp.opencode_kind(&agent), Some("opencode"));
    b.turn(&agent, &warm.session_id, "STATE").await;
    assert_eq!((b.log.said()["mode"].clone(), b.log.said()["off"].clone()), (json!("build"), json!(false)));
    b.acp.kill(&agent).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_session_in_an_untrusted_folder_loads_no_project_config() {
    let Some(b) = Bench::new(&[]).await else { return };
    std::fs::write(b.dir.path().join("work/opencode.json"), r#"{"plugins":["x"]}"#).unwrap();
    let agent = b.acp.spawn(b.config.clone()).await.unwrap().agent_id;
    crate::acp::vendor::claude_trust::enforce_for_test(&agent.0);
    let chat = b.open(&agent, SessionCreationContext::default()).await;
    b.turn(&agent, &chat.session_id, "STATE").await;
    assert_eq!(b.log.said()["off"], true);
    b.acp.kill(&agent).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_asking_sub_agent_runs_in_the_asking_mode() {
    let Some(b) = Bench::new(&[("MOCK_VERSION", "2.6.0")]).await else { return };
    let mut profile = SubagentProfile::default_for("acp-registry:opencode");
    let (agent, session) = b.child(false).await;
    hold_opencode(&b.acp, &agent, &session, &profile).await.unwrap();
    b.turn(&agent, &session, "STATE").await;
    assert_eq!(b.log.said()["mode"], "troupe-ask");
    // A chosen mode that does not exist leaves the asking one.
    profile.mode = Some("gone".into());
    hold_opencode(&b.acp, &agent, &session, &profile).await.unwrap();
    b.turn(&agent, &session, "STATE").await;
    assert_eq!(b.log.said()["mode"], "troupe-ask");
    profile.mode = Some("build".into());
    b.acp.set_mode(&agent, session.clone(), "build".into()).await.unwrap();
    hold_opencode(&b.acp, &agent, &session, &profile).await.unwrap();
    b.turn(&agent, &session, "STATE").await;
    assert_eq!(b.log.said()["mode"], "build");
    b.acp.kill(&agent).await.unwrap();

    let (agent, session) = b.child(true).await;
    profile.approvals = SubagentApprovals::AllowAll;
    profile.mode = None;
    hold_opencode(&b.acp, &agent, &session, &profile).await.unwrap();
    b.turn(&agent, &session, "STATE").await;
    assert_eq!(b.log.said()["mode"], "build");
    let free = crate::crew::session_asking::ask_first(&b.acp, &agent, &session, &of_a_group()).await;
    assert!(free.is_err_and(|why| why.contains("start a new one")));
    b.acp.kill(&agent).await.unwrap();

    // A run from before this change resumes in the asking mode.
    let again = b.acp
        .spawn_private(b.config.clone(), None, &crate::acp::claude_agent::LaunchChat::None, vec![b.log.clone()], SubagentSessions::Orchestrated)
        .await
        .unwrap()
        .agent_id;
    b.acp.load_child_session(&again, session.clone(), b.cwd(), origin(false)).await.unwrap();
    b.turn(&again, &session, "STATE").await;
    assert_eq!(b.log.said()["mode"], "troupe-ask");
    crate::crew::session_asking::ask_first(&b.acp, &again, &session, &of_a_group()).await.unwrap();
    b.acp.kill(&again).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_of_a_sub_agent_goes_the_way_of_ask_user() {
    let Some(b) = Bench::new(&[]).await else { return };
    let (agent, session) = b.child(false).await;
    let server = b.acp.host_plan_server_for_tests();
    let answer = async {
        for _ in 0..500 {
            if let Some(id) = server.open_ask_ids().pop() {
                let answered = server.answer_ask_for_session(&session.0, &id, vec!["B".into()]);
                assert_eq!(answered.expect("the run's question").card_session_id, "root");
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no question");
    };
    tokio::join!(b.turn(&agent, &session, "ASK"), answer);
    assert_eq!(b.log.said(), json!({ "action": "accept", "content": { "q0": "B" } }));
    assert!(b.log.of("acp:elicitation_request").is_empty());
    b.acp.kill(&agent).await.unwrap();
}

#[test]
fn forms_become_questions_and_answers_go_back() {
    let form = json!({ "mode": "form", "message": "Questions", "requestedSchema": { "type": "object", "required": [], "properties": {
        "q10": { "type": "string", "title": "Free", "description": "Why?", "oneOf": [] },
        "q10_custom": { "type": "string" },
        "q2": { "type": "array", "title": "Many", "description": "Which?", "items": { "anyOf": [{ "const": "c", "title": "C" }] } },
        "q2_custom": { "type": "string" }
    } } });
    let questions = questions::read(&form).unwrap();
    assert_eq!(questions[0].input.question, "Which?");
    assert!(questions[0].input.multi_select && questions[1].input.allow_free_text);
    let mut content = serde_json::Map::new();
    questions[0].fill(&json!({ "answers": ["C"], "free_text": "D" }), &mut content);
    questions[1].fill(&json!({ "answers": [], "free_text": "so" }), &mut content);
    assert_eq!(Value::Object(content), json!({ "q2": ["c"], "q2_custom": "D", "q10_custom": "so" }));
    let renamed = json!({ "mode": "form", "requestedSchema": { "required": [], "properties": {
        "troupe_oc_q000": { "type": "array", "title": "Free", "description": "Why?", "items": { "anyOf": [] } },
        "troupe_oc_q000_custom": { "type": "string" }
    } } });
    let mut content = serde_json::Map::new();
    questions::read(&renamed).unwrap()[0].fill(&json!({ "answers": [], "free_text": "so" }), &mut content);
    assert_eq!(Value::Object(content), json!({ "troupe_oc_q000_custom": "so" }));
    let consent = json!({ "mode": "form", "requestedSchema": { "required": ["choice"], "properties": { "choice": { "type": "string", "oneOf": [] } } } });
    assert!(questions::read(&consent).is_none());
}

#[cfg(all(test, unix))]
#[path = "opencode_safety_real_tests.rs"]
mod real;

/// An approval the user saved in OpenCode answers for them, so where a person
/// is promised the question only a process without saved ones counts.
#[test]
fn only_an_opencode_without_saved_approvals_asks_for_a_crew_member() {
    let config = AgentConfig {
        config_id: Some("acp-registry:opencode".into()),
        name: "OpenCode".into(),
        command: "opencode".into(),
        args: vec!["acp".into()],
        env: HashMap::new(),
        allow_terminal: false,
    };
    let acp = AcpManager::new(vec![]);
    let agent = AgentId("asks-for-a-member".into());
    assert_eq!(acp.opencode_kind_that_asks(&agent), None);
    approval_reach::learn_agent(&agent.0, &config, Some("OpenCode"));
    let unguarded = Some(approval_reach::OPENCODE_UNGUARDED);
    assert_eq!(acp.opencode_kind_that_asks(&agent), unguarded);
    for (strict, kind) in [(false, unguarded), (true, Some("opencode"))] {
        let _running = safety::test_asks(&agent.0, strict);
        assert_eq!(acp.opencode_kind(&agent), Some("opencode"));
        assert_eq!(acp.opencode_kind_that_asks(&agent), kind);
    }
    approval_reach::forget_agent(&agent.0);
}
