//! OpenCode sessions through the production connection, against a scripted
//! agent that keeps its sessions on disk as OpenCode 2.7 does.

use serde_json::{json, Value};

use super::*;
use crate::acp::oneshot::{OneShotRequest, OneShotSession};
use crate::acp::session_fork::{delete_stored_session, fork_session, ForkError, ForkRequest};
use crate::web::prompt_turn::{run_prompt_turn, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

const MOCK: &str = r##"
import json, os, sys, uuid

here = os.path.dirname(os.path.abspath(__file__))
fresh = set()

def send(obj):
    sys.stdout.write(json.dumps(dict(obj, jsonrpc="2.0")) + "\n")
    sys.stdout.flush()

def ok(result):
    send({"id": rid, "result": result})

def bad(message, data):
    send({"id": rid, "error": {"code": -32602, "message": "Invalid params: " + message, "data": data}})

def missing():
    bad("session not found: " + sid, {"sessionId": sid})

def path(sid):
    return os.path.join(here, sid + ".json")

def load(sid):
    with open(path(sid)) as f:
        return json.load(f)

def save(sid, s):
    with open(path(sid), "w") as f:
        json.dump(s, f)

def update(body):
    send({"method": "session/update", "params": {"sessionId": sid, "update": body}})

def offered():
    models, modes = ["mock/m1", "mock/m2"], ["build", "plan"]
    gone = os.path.join(here, "gone")
    if os.path.exists(gone):
        models, modes = ["mock/m1"], ["build"]
    try:
        extra = json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT") or "{}")
    except ValueError:
        extra = {}
    for key in ("agents", "agent"):
        modes += [m for m in (extra.get(key) or {}) if m not in modes]
    return models, modes, extra.get("default_agent") or "build"

def controls(s):
    models, modes, _ = offered()
    pick = lambda vs: [{"value": v, "name": v} for v in vs]
    return {"configOptions": [
        {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": s["model"], "options": pick(models)},
        {"id": "mode", "name": "Session Mode", "category": "mode", "type": "select", "currentValue": s["mode"], "options": pick(modes)}],
        "modes": {"currentModeId": s["mode"], "availableModes": [{"id": m, "name": m} for m in modes]}}

def choose(key, value):
    models, modes, _ = offered()
    if value not in (models if key == "model" else modes):
        bad(key + " not found: " + value, {})
        return False
    s = load(sid)
    s[key] = value
    save(sid, s)
    return True

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    sid = params.get("sessionId")
    with open(os.path.join(here, "journal"), "a") as f:
        f.write(json.dumps({"method": method, "params": params,
                            "isolated": os.environ.get("OPENCODE_CONFIG_PROJECT_DISABLE")}) + "\n")
    if method == "initialize":
        caps = {k: {} for k in ("close", "delete", "fork", "list", "resume")}
        ok({"protocolVersion": 1, "authMethods": [], "agentInfo": {"name": "OpenCode", "version": "2.7.0"},
            "agentCapabilities": {"loadSession": True, "sessionCapabilities": caps}})
    elif method == "session/new":
        sid = "ses_" + uuid.uuid4().hex
        s = {"cwd": params["cwd"], "model": "mock/m1", "mode": offered()[2], "turns": []}
        save(sid, s)
        fresh.add(sid)
        ok(dict(controls(s), sessionId=sid))
    elif method == "session/list":
        ids = sorted(n[:-5] for n in os.listdir(here) if n.startswith("ses_"))
        rows = [{"sessionId": i, "cwd": load(i)["cwd"], "title": "chat"} for i in ids]
        rows.append({"sessionId": "kid", "cwd": here, "title": "kid",
                     "_meta": {"opencode/child-session": {"id": "kid", "parentID": ids[0] if ids else "x"}}})
        ok({"sessions": rows, "nextCursor": "more"})
    elif method == "session/close":
        if sid in fresh and os.path.exists(path(sid)):
            os.remove(path(sid))
        fresh.discard(sid)
        ok({})
    elif method == "session/delete":
        if os.path.exists(path(sid)):
            os.remove(path(sid))
        ok({})
    elif sid and rid is not None and not os.path.exists(path(sid)):
        missing()
    elif method in ("session/resume", "session/load"):
        ok(controls(load(sid)))
    elif method == "session/fork":
        s = load(sid)
        if not s["turns"]:
            bad("Cannot fork empty session: " + sid, {})
            continue
        fork = "ses_" + uuid.uuid4().hex
        save(fork, s)
        ok(dict(controls(s), sessionId=fork))
    elif method == "session/set_config_option":
        if choose(params["configId"], params["value"]):
            ok({"configOptions": controls(load(sid))["configOptions"]})
    elif method == "session/set_mode":
        if choose("mode", params["modeId"]):
            ok({})
    elif method == "session/prompt":
        fresh.discard(sid)
        s = load(sid)
        text = params["prompt"][0]["text"]
        s["turns"].append(text)
        save(sid, s)
        update({"sessionUpdate": "agent_message_chunk", "messageId": uuid.uuid4().hex,
                "content": {"type": "text", "text": "re: " + text}})
        ok({"stopReason": "end_turn"})
    elif method and rid is not None:
        ok({})
"##;

struct Host {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    store: Arc<SessionPersistence>,
    config: AgentConfig,
    root: tempfile::TempDir,
    turns: std::sync::atomic::AtomicU32,
}

impl Host {
    async fn start() -> Option<Self> {
        let Some(python) = super::super::real_loop_tests::find_python() else {
            if std::env::var("TERMUL_SKIP_REAL_LOOP_TESTS").as_deref() == Ok("1") {
                return None;
            }
            panic!("opencode session tests need python3 on PATH");
        };
        let root = tempfile::tempdir().unwrap();
        let at = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(at("mock.py"), MOCK).unwrap();
        std::fs::create_dir(at("work")).unwrap();
        std::fs::create_dir(at("home")).unwrap();
        let store = SessionPersistence::open(root.path().join("store"))
            .await
            .unwrap();
        let relay = Arc::new(WsRelaySink::with_persistence(64, store.clone()));
        let acp = Arc::new(AcpManager::with_persistence(
            vec![relay.clone()],
            store.clone(),
        ));
        let mut env: HashMap<String, String> = HashMap::new();
        for name in ["HOME", "USERPROFILE", "XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
            env.insert(name.into(), at("home"));
        }
        let config = AgentConfig {
            config_id: Some("acp-registry:opencode".into()),
            name: "OpenCode".into(),
            command: python.into(),
            args: vec!["-u".into(), at("mock.py"), "acp".into()],
            env,
            allow_terminal: false,
        };
        Some(Self {
            acp,
            relay,
            store,
            config,
            root,
            turns: Default::default(),
        })
    }

    fn cwd(&self) -> String {
        self.root.path().join("work").to_string_lossy().into_owned()
    }

    async fn spawn(&self) -> AgentId {
        self.acp.spawn(self.config.clone()).await.unwrap().agent_id
    }

    async fn open(&self, agent: &AgentId, ephemeral: bool) -> SessionId {
        let context = SessionCreationContext {
            project_id: Some("p1".into()),
            ephemeral,
            ..Default::default()
        };
        let made = self
            .acp
            .new_session_with_context(agent, self.cwd(), vec![], context)
            .await
            .unwrap();
        self.relay.seed_session_for_test(&made.session_id.0);
        made.session_id
    }

    async fn say(&self, agent: &AgentId, chat: &SessionId, text: &str) -> Result<(), String> {
        let blocks = vec![ContentBlock::Text(
            agent_client_protocol::v1::schema::TextContent::new(text),
        )];
        let n = self.turns.fetch_add(1, Ordering::SeqCst);
        let request = PromptTurnRequest {
            agent_id: agent.clone(),
            session_id: chat.clone(),
            content: blocks.clone(),
            record_content: blocks,
            turn_id: Some(format!("t{n}")),
            origin: TurnOrigin::User,
        };
        tokio::time::timeout(
            Duration::from_secs(30),
            run_prompt_turn(&self.acp, &self.relay, request),
        )
        .await
        .expect("the turn ends")
        .map(|_| ())
        .map_err(|error| error.into_message())
    }

    async fn resume(
        &self,
        agent: &AgentId,
        chat: &SessionId,
    ) -> Result<SessionReopenOutcome, String> {
        self.acp
            .resume_session(agent, chat.clone(), self.cwd(), vec![], Some(vec![]))
            .await
    }

    fn file(&self, session: &str) -> PathBuf {
        self.root.path().join(format!("{session}.json"))
    }

    fn kept(&self, session: &str) -> Option<Value> {
        serde_json::from_slice(&std::fs::read(self.file(session)).ok()?).ok()
    }

    fn lose(&self, session: &str) {
        std::fs::remove_file(self.file(session)).unwrap();
    }

    fn sent(&self, method: &str) -> Vec<Value> {
        std::fs::read_to_string(self.root.path().join("journal"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|frame| frame["method"] == method)
            .collect()
    }

    /// The hidden text of the last prompt.
    fn hidden(&self) -> String {
        let last = self.sent("session/prompt").pop().unwrap();
        last["params"]["prompt"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|block| block["text"].as_str())
            .filter(|text| text.starts_with("# Conversation handoff"))
            .collect()
    }

    async fn payload(&self, chat: &SessionId) -> Value {
        self.store.flush_session(&chat.0).await.unwrap();
        json!(self.store.session_payload_async(&chat.0).await.unwrap())
    }

    async fn notices(&self, chat: &SessionId) -> Vec<Value> {
        let payload = self.payload(chat).await;
        payload["toolCalls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|call| call["title"] == NOTICE)
            .cloned()
            .collect()
    }

    async fn fork(&self, chat: &SessionId, before: Option<&str>) -> Result<String, ForkError> {
        let request = ForkRequest {
            session_id: chat.0.clone(),
            before_message_id: before.map(str::to_string),
            command_id: None,
        };
        fork_session(&self.acp, &self.store, request, || Ok(()))
            .await
            .map(|made| made.session_id)
    }
}

fn choice(outcome: &SessionReopenOutcome, id: &str) -> String {
    json!(outcome.config_options)
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == id)
        .unwrap()["currentValue"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn only_the_same_agent_goes_on() {
    let (old, new) = (
        Some("config:acp-registry:opencode-v2"),
        Some("config:acp-registry:opencode"),
    );
    assert!(same_agent(old, new));
    assert!(same_agent(Some("config:mine"), Some("config:mine")));
    assert!(!same_agent(Some("config:acp-registry:claude-acp"), new));
    assert!(!same_agent(None, new));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_reopen_skips_a_model_and_mode_that_are_gone() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let chat = host.open(&agent, false).await;
    host.acp
        .set_model(&agent, chat.clone(), "mock/m2".into())
        .await
        .unwrap();
    host.acp
        .set_mode(&agent, chat.clone(), "plan".into())
        .await
        .unwrap();
    host.say(&agent, &chat, "one").await.unwrap();
    host.store.flush_session(&chat.0).await.unwrap();
    assert_eq!(
        host.store.metadata(&chat.0).unwrap().model_id.as_deref(),
        Some("mock/m2")
    );
    host.acp.kill(&agent).await.unwrap();
    std::fs::write(host.root.path().join("gone"), "").unwrap();

    let again = crate::acp::chat_turn::owner_for_send(&host.acp, &chat)
        .await
        .expect("the chat reopens");
    let now = host.kept(&chat.0).unwrap();
    assert_eq!(
        (&now["model"], &now["mode"]),
        (&json!("mock/m1"), &json!("build"))
    );
    host.store.flush_session(&chat.0).await.unwrap();
    assert_eq!(
        host.store.metadata(&chat.0).unwrap().model_id.as_deref(),
        Some("mock/m1")
    );
    let left = std::fs::read_dir(host.root.path())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("ses_")
        })
        .count();
    assert_eq!(left, 1, "the session that told the defaults is gone");
    host.say(&again, &chat, "two").await.unwrap();
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_chat_goes_on_silently_in_a_new_session() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let chat = host.open(&agent, false).await;
    host.acp
        .set_mode(&agent, chat.clone(), "plan".into())
        .await
        .unwrap();
    host.acp
        .set_model(&agent, chat.clone(), "mock/m2".into())
        .await
        .unwrap();
    // OpenCode drops a session closed before its first prompt.
    host.acp.close_session(&agent, chat.clone()).await.unwrap();
    assert!(host.kept(&chat.0).is_none());

    let opened = host.resume(&agent, &chat).await.expect("the chat reopens");
    assert_eq!(choice(&opened, "mode"), "plan");
    assert_eq!(choice(&opened, "model"), "mock/m2");
    let session = relink::session_of(&host.store, &chat.0);
    assert_ne!(session, chat.0);
    let live = opencode::live(&agent.0).unwrap();
    assert_eq!(live.root(&session).as_deref(), Some(chat.0.as_str()));
    host.say(&agent, &chat, "hello").await.unwrap();
    assert_eq!(host.hidden(), "");
    assert_eq!(host.kept(&session).unwrap()["turns"], json!(["hello"]));
    let payload = host.payload(&chat).await;
    assert_eq!(payload["messages"][1]["blocks"][0]["text"], "re: hello");
    assert!(host.notices(&chat).await.is_empty());

    // A later process finds the same session, and lists it as the chat.
    host.acp.kill(&agent).await.unwrap();
    let agent = host.spawn().await;
    host.acp
        .load_session(&agent, chat.clone(), host.cwd(), vec![], Some(vec![]))
        .await
        .unwrap();
    assert_eq!(host.sent("session/new").len(), 2);
    let listed = host.acp.list_sessions(&agent, None, None).await.unwrap();
    assert_eq!(listed.sessions[0].session_id.0.as_ref(), chat.0);

    host.acp
        .delete_persisted_session(&host.store, &chat.0)
        .await
        .unwrap();
    assert_eq!(relink::link_of(&host.store, &chat.0), None);
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_with_history_goes_on_with_a_summary() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let chat = host.open(&agent, false).await;
    host.say(&agent, &chat, "build a parser").await.unwrap();
    host.acp.kill(&agent).await.unwrap();
    host.lose(&chat.0);
    crate::crew::told::test_tell(&chat.0);

    let agent = crate::acp::chat_turn::owner_for_send(&host.acp, &chat)
        .await
        .expect("the host reopens the chat");
    // A crew member's agent gets its role and notes again.
    assert!(!crate::crew::told::test_was_told(&chat.0));
    let notices = host.notices(&chat).await;
    assert_eq!(notices.len(), 1);
    assert!(notices[0]["content"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("User: build a parser"));
    assert!(matches!(
        host.fork(&chat, None).await,
        Err(ForkError::Refused(_))
    ));

    // The summary waits over a restart.
    host.acp.kill(&agent).await.unwrap();
    let agent = host.spawn().await;
    host.resume(&agent, &chat).await.unwrap();
    host.say(&agent, &chat, "go on").await.unwrap();
    let summary = host.hidden();
    assert!(
        summary.contains("User: build a parser\nAgent: re: build a parser"),
        "{summary}"
    );
    host.say(&agent, &chat, "more").await.unwrap();
    assert_eq!(host.hidden(), "");
    assert_eq!(host.notices(&chat).await.len(), 1);
    assert_eq!(
        host.payload(&chat).await["messages"]
            .as_array()
            .unwrap()
            .len(),
        6
    );

    let fork = host.fork(&chat, None).await.unwrap();
    assert_eq!(host.kept(&fork).unwrap()["turns"], json!(["go on", "more"]));
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_lost_while_open_is_released_and_goes_on() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let chat = host.open(&agent, false).await;
    host.lose(&chat.0);
    let error = host.say(&agent, &chat, "first").await.unwrap_err();
    assert!(error.starts_with(ACP_SESSION_LOST), "{error}");
    host.resume(&agent, &chat).await.unwrap();
    host.say(&agent, &chat, "first").await.unwrap();
    assert_eq!(host.hidden(), "");
    assert!(host.notices(&chat).await.is_empty());
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_session_is_tagged_not_found() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let error = host
        .resume(&agent, &SessionId("ses_unknown".into()))
        .await
        .unwrap_err();
    assert!(error.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX), "{error}");
    assert!(host.sent("session/new").is_empty());
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_list_leaves_subagent_sessions_out() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let chat = host.open(&agent, false).await;
    let listed = host.acp.list_sessions(&agent, None, None).await.unwrap();
    let ids: Vec<&str> = listed
        .sessions
        .iter()
        .map(|s| s.session_id.0.as_ref())
        .collect();
    assert_eq!(ids, [chat.0.as_str()]);
    assert_eq!(listed.next_cursor.as_deref(), Some("more"));
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_whole_chat_forks_without_project_config() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let caps = json!(host.acp.capabilities(&agent).unwrap());
    assert_eq!(
        caps["_meta"]["troupe/fork"],
        json!({ "supported": true, "atMessage": false })
    );
    let chat = host.open(&agent, false).await;
    host.say(&agent, &chat, "one").await.unwrap();
    host.say(&agent, &chat, "two").await.unwrap();
    assert_eq!(
        host.fork(&chat, Some("turn:t1")).await,
        Err(ForkError::Refused("OpenCode can only fork a whole chat."))
    );
    host.acp.kill(&agent).await.unwrap();

    let fork = host.fork(&chat, None).await.expect("a stopped chat forks");
    assert_eq!(host.kept(&fork).unwrap()["turns"], json!(["one", "two"]));
    let sent = &host.sent("session/fork")[0];
    assert_eq!(sent["isolated"], "1");
    assert_eq!(
        sent["params"],
        json!({ "sessionId": chat.0, "cwd": host.cwd(), "mcpServers": [] })
    );
    let copy = host.payload(&SessionId(fork)).await;
    assert_eq!(copy["messages"].as_array().unwrap().len(), 4);

    host.lose(&chat.0);
    match host.fork(&chat, None).await {
        Err(ForkError::Refused(why)) => assert!(why.starts_with("OpenCode no longer has"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn temporary_sessions_are_deleted_in_opencode() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let helper = host.open(&agent, true).await;
    let blocks = vec![ContentBlock::Text(
        agent_client_protocol::v1::schema::TextContent::new("commit"),
    )];
    let started = host
        .acp
        .start_prompt(&agent, helper.clone(), blocks, None, None)
        .await
        .unwrap();
    host.acp.wait_prompt(started).await.unwrap();
    assert!(host.kept(&helper.0).is_some());
    host.acp
        .dispose_ephemeral_session(&agent, helper.clone())
        .await
        .unwrap();
    assert!(host.kept(&helper.0).is_none());

    // A sub-agent's run can resume.
    let run = host
        .acp
        .spawn_private(
            host.config.clone(),
            None,
            &crate::acp::claude_agent::LaunchChat::None,
            vec![],
            SubagentSessions::Orchestrated,
        )
        .await
        .unwrap()
        .agent_id;
    let child = host.open(&run, true).await;
    host.acp
        .dispose_ephemeral_session(&run, child.clone())
        .await
        .unwrap();
    assert_eq!(host.sent("session/delete").len(), 1);
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_shot_session_is_deleted_before_it_stops() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let mut run = OneShotSession::start(
        &host.acp,
        OneShotRequest {
            config: host.config.clone(),
            cwd: host.cwd(),
            model: None,
            project_id: None,
            tools: Default::default(),
            mcp_servers: vec![],
            forbid_tools: false,
        },
    )
    .await
    .unwrap();
    run.prompt("work", Duration::from_secs(30)).await.unwrap();
    run.dispose().await;
    let deleted = host.sent("session/delete");
    assert_eq!(deleted.len(), 1);
    let session = deleted[0]["params"]["sessionId"].as_str().unwrap();
    assert!(host.kept(session).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_chat_is_deleted_in_opencode_only_on_request() {
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host.spawn().await;
    let kept = host.open(&agent, false).await;
    let gone = host.open(&agent, false).await;
    host.say(&agent, &kept, "one").await.unwrap();
    host.say(&agent, &gone, "two").await.unwrap();
    host.acp.kill(&agent).await.unwrap();

    host.acp
        .delete_persisted_session(&host.store, &kept.0)
        .await
        .unwrap();
    assert!(host.kept(&kept.0).is_some());

    delete_stored_session(&host.acp, &gone.0).await.unwrap();
    assert!(host.kept(&gone.0).is_none());
    assert_eq!(host.sent("session/delete")[0]["isolated"], "1");
    assert!(delete_stored_session(&host.acp, "ses_unknown")
        .await
        .is_err());
}

#[path = "opencode_real_tests.rs"]
mod real;
