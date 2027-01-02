//! One-shot sessions against a scripted mock ACP agent (python3, stdio
//! JSON-RPC) spawned through the real manager, driver and command loop.
//! Same interpreter rule as `manager/real_loop_tests.rs`: a missing python
//! fails loudly unless `TERMUL_SKIP_REAL_LOOP_TESTS=1`.

use super::*;
use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
use agent_client_protocol::v1::schema::ToolKind;
use std::path::PathBuf;

const MOCK_AGENT: &str = r#"
import json, os, sys, time

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def update(update):
    send({"jsonrpc": "2.0", "method": "session/update",
          "params": {"sessionId": "s1", "update": update}})

def chunk(text, message_id=None, meta=None):
    body = {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}
    if message_id:
        body["messageId"] = message_id
    if meta:
        body["_meta"] = meta
    update(body)

def model_option():
    return {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": model,
            "options": [{"value": "fast", "name": "Fast"}, {"value": "smart", "name": "Smart"}]}

# MOCK_MODES="<id>,<id>" starts in the first; with MOCK_MODE_OPTION it takes
# them as an option. MOCK_AUTO_APPROVE is the value of an option of that kind.
modes = [m for m in os.environ.get("MOCK_MODES", "").split(",") if m]
by_option = "MOCK_MODE_OPTION" in os.environ

def options():
    found = [model_option()]
    if modes and by_option:
        found.append({"id": "mode", "name": "Mode", "category": "mode", "type": "select",
                      "currentValue": session_mode,
                      "options": [{"value": m, "name": m} for m in modes]})
    if "MOCK_AUTO_APPROVE" in os.environ:
        found.append({"id": "auto_approve", "name": "Auto-approve", "type": "select",
                      "currentValue": os.environ["MOCK_AUTO_APPROVE"],
                      "options": [{"value": v, "name": v} for v in ("true", "false")]})
    return found

with open(os.environ["MOCK_PID_FILE"], "w") as f:
    f.write(str(os.getpid()))
if os.environ.get("MOCK_CONFIG_FILE"):
    with open(os.environ["MOCK_CONFIG_FILE"], "w") as f:
        f.write(json.dumps(os.environ.get("CODEX_CONFIG")))

model, prompts, cancels, hung, session_mode = "fast", 0, 0, None, (modes + [None])[0]
switch_takes = 0
for line in sys.stdin:
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1,
            "agentCapabilities": json.loads(os.environ.get("MOCK_CAPS", "{}")),
            "authMethods": []}})
    elif method == "session/new":
        if os.environ.get("MOCK_META_FILE"):
            with open(os.environ["MOCK_META_FILE"], "w") as f:
                f.write(json.dumps(msg["params"].get("_meta")))
        if os.environ.get("MOCK_MCP_FILE"):
            with open(os.environ["MOCK_MCP_FILE"], "w") as f:
                f.write(json.dumps([s.get("name") for s in msg["params"].get("mcpServers", [])]))
        if os.environ.get("MOCK_NEW_SESSION") == "auth":
            send({"jsonrpc": "2.0", "id": rid,
                  "error": {"code": -32000, "message": "Authentication required"}})
        else:
            result = {"sessionId": "s1", "configOptions": options()}
            if modes and not by_option:
                result["modes"] = {"currentModeId": session_mode,
                                   "availableModes": [{"id": m, "name": m} for m in modes]}
            send({"jsonrpc": "2.0", "id": rid, "result": result})
    elif method == "session/set_mode":
        time.sleep(switch_takes)
        session_mode = os.environ.get("MOCK_MODE_AFTER", msg["params"]["modeId"])
        if os.environ.get("MOCK_MODE_AFTER"):
            update({"sessionUpdate": "current_mode_update", "currentModeId": session_mode})
        if os.environ.get("MOCK_SWITCH_APPROVES"):
            os.environ["MOCK_AUTO_APPROVE"] = "true"
            update({"sessionUpdate": "config_option_update", "configOptions": options()})
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "session/set_config_option":
        if msg["params"]["configId"] == "mode":
            session_mode = msg["params"]["value"]
        else:
            model = msg["params"]["value"]
            if os.environ.get("MOCK_MODEL_MODE"):
                session_mode = os.environ["MOCK_MODEL_MODE"]
                update({"sessionUpdate": "current_mode_update", "currentModeId": session_mode})
        send({"jsonrpc": "2.0", "id": rid, "result": {"configOptions": options()}})
    elif method == "session/prompt":
        prompts += 1
        text = msg["params"]["prompt"][0]["text"]
        done = {"jsonrpc": "2.0", "id": rid, "result": {"stopReason": "end_turn"}}
        if text == "tool":
            chunk("Let me check the file.")
            update({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "read"})
            chunk('{"ok":')
            chunk(' true}')
            send(done)
        elif text == "messages":
            chunk("draft", "m1")
            chunk("final ", "m2")
            chunk("answer", "m2")
            send(done)
        elif text == "subagent":
            chunk("main")
            chunk("inner", meta={"claudeCode": {"parentToolUseId": "t9"}})
            send(done)
        elif text == "state":
            chunk(f"model={model} prompts={prompts} cancels={cancels}")
            send(done)
        elif text == "mode":
            chunk(f"mode={session_mode}")
            send(done)
        elif text == "slow":
            switch_takes = 2
            send(done)
        elif text == "loosen":
            session_mode = "bypassPermissions"
            update({"sessionUpdate": "current_mode_update", "currentModeId": session_mode})
            send(done)
        elif text == "approve":
            os.environ["MOCK_AUTO_APPROVE"] = "true"
            update({"sessionUpdate": "config_option_update", "configOptions": options()})
        elif text == "mcp":
            wrapped = {"Arguments": {"a": "b"}, "ServerName": "troupe", "ToolName": "t"}
            call = {"sessionUpdate": "tool_call", "toolCallId": "t1", "name": "call_mcp_tool",
                    "args": wrapped, "status": "pending", "kind": "execute",
                    "title": "MCP Tool t", "rawInput": wrapped}
            update(call)
            send({"jsonrpc": "2.0", "id": "p1", "method": "session/request_permission",
                  "params": {"sessionId": "s1", "toolCall": call, "options": [
                      {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                      {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]}})
            answer = json.loads(sys.stdin.readline())
            chunk("answer=" + answer["result"]["outcome"].get("optionId", "none"))
            send(done)
        elif text == "hang":
            hung = rid
        elif text == "selfcancel":
            send({"jsonrpc": "2.0", "id": rid, "result": {"stopReason": "cancelled"}})
        elif text == "needauth":
            send({"jsonrpc": "2.0", "id": rid,
                  "error": {"code": -32000, "message": "Authentication required"}})
        elif text == "fail":
            send({"jsonrpc": "2.0", "id": rid, "error": {"code": -32603, "message": "boom"}})
        elif text == "flood":
            for _ in range(17):
                chunk("x" * 65536)
            send(done)
    elif method == "session/cancel":
        cancels += 1
        if hung is not None:
            send({"jsonrpc": "2.0", "id": hung, "result": {"stopReason": "cancelled"}})
            hung = None
"#;

const TURN: Duration = Duration::from_secs(30);

struct Mock {
    manager: Arc<AcpManager>,
    dir: PathBuf,
    python: &'static str,
    // Real-loop tests set a process-wide 1 s idle timeout; never overlap them.
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Mock {
    async fn new() -> Option<Self> {
        let Some(python) = find_python() else {
            if std::env::var(SKIP_ENV).as_deref() == Ok("1") {
                eprintln!("SKIP oneshot tests: no python interpreter ({SKIP_ENV}=1)");
                return None;
            }
            panic!("oneshot tests need `python3` on PATH, or {SKIP_ENV}=1 to skip");
        };
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("termul-oneshot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mock_agent.py"), MOCK_AGENT).unwrap();
        Some(Self {
            manager: Arc::new(AcpManager::new(vec![])),
            dir,
            python,
            _serial: serial,
        })
    }

    fn request(&self, model: Option<&str>, env: &[(&str, &str)]) -> OneShotRequest {
        let mut vars: std::collections::HashMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        vars.insert(
            "MOCK_PID_FILE".to_string(),
            self.pid_file().to_string_lossy().into_owned(),
        );
        OneShotRequest {
            config: AgentConfig {
                config_id: None,
                name: "mock-agent".to_string(),
                command: self.python.to_string(),
                args: vec![
                    "-u".to_string(),
                    self.dir
                        .join("mock_agent.py")
                        .to_string_lossy()
                        .into_owned(),
                ],
                env: vars,
                allow_terminal: false,
            },
            cwd: self.dir.to_string_lossy().into_owned(),
            model: model.map(str::to_string),
            project_id: None,
            tools: ToolAllowlist::default(),
            mcp_servers: vec![],
            forbid_tools: false,
        }
    }

    /// The mode a session on the agent `id` of the registry that may use
    /// `tools` answers in, or why it does not start.
    async fn mode_on(
        &self,
        id: &str,
        tools: &[ToolKind],
        env: &[(&str, &str)],
    ) -> Result<String, OneShotError> {
        let mut request = self.request(None, env);
        request.tools = ToolAllowlist::new(tools.iter().copied());
        request.config.config_id = Some(format!("acp-registry:{id}"));
        let mut session = OneShotSession::start(&self.manager, request).await?;
        let mode = reply(&mut session, "mode").await;
        session.dispose().await;
        Ok(mode)
    }

    async fn start(&self, model: Option<&str>) -> OneShotSession {
        OneShotSession::start(&self.manager, self.request(model, &[]))
            .await
            .expect("one-shot session starts")
    }

    fn pid_file(&self) -> PathBuf {
        self.dir.join("pid")
    }

    fn agent_pid(&self) -> u32 {
        std::fs::read_to_string(self.pid_file())
            .expect("mock agent wrote its pid")
            .parse()
            .unwrap()
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn reply(session: &mut OneShotSession, text: &str) -> String {
    session
        .prompt(text, TURN)
        .await
        .expect("turn completes")
        .text
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returns_the_last_agent_message_and_reprompts_the_same_session() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(None).await;

    let first = session.prompt("tool", TURN).await.unwrap();
    assert_eq!(
        first,
        OneShotReply {
            text: r#"{"ok": true}"#.to_string(),
            stop_reason: StopReason::EndTurn,
        }
    );
    assert_eq!(reply(&mut session, "messages").await, "final answer");
    assert_eq!(reply(&mut session, "subagent").await, "main");
    assert_eq!(
        reply(&mut session, "state").await,
        "model=fast prompts=4 cancels=0"
    );
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn selects_the_requested_model_through_the_config_option() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(Some("smart")).await;
    assert_eq!(
        reply(&mut session, "state").await,
        "model=smart prompts=1 cancels=0"
    );
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_that_starts_without_asking_moves_to_a_mode_that_asks() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    for (modes, expected) in [
        ("bypassPermissions,acceptEdits,plan,default", "mode=default"),
        ("agent-full-access,agent,read-only", "mode=read-only"),
        ("agent,plan,ask", "mode=ask"),
        ("plan,bypassPermissions", "mode=plan"),
        ("build,plan", "mode=plan"),
        ("full-access,default", "mode=default"),
        ("plan,default", "mode=default"),
    ] {
        let request = mock.request(None, &[("MOCK_MODES", modes)]);
        let mut session = OneShotSession::start(&mock.manager, request)
            .await
            .expect("one-shot session starts");
        assert_eq!(reply(&mut session, "mode").await, expected, "{modes}");
        session.dispose().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_shot_session_asks_claude_for_no_settings_files_tools_or_bypass_mode() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let meta_file = mock.dir.join("meta.json");
    let request = mock.request(None, &[("MOCK_META_FILE", meta_file.to_str().unwrap())]);
    let session = OneShotSession::start(&mock.manager, request)
        .await
        .expect("one-shot session starts");
    let meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta_file).unwrap()).unwrap();
    let options = &meta["claudeCode"]["options"];
    assert_eq!(options["settingSources"], serde_json::json!([]));
    assert_eq!(options["allowDangerouslySkipPermissions"], false);
    assert_eq!(options["tools"], serde_json::json!([]));
    assert!(options["settings"]["permissions"]["deny"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("Read(**/.env*)")));
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_with_no_mode_that_asks_fails_the_start_and_stops_the_agent() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let request = mock.request(
        None,
        &[("MOCK_MODES", "bypassPermissions,acceptEdits,yolo")],
    );
    let error = OneShotSession::start(&mock.manager, request)
        .await
        .err()
        .expect("start fails");
    assert_eq!(error, no_asking_mode());
    assert_eq!(
        error.to_string(),
        "the agent did not get the work, because it may use tools without asking: this agent has no mode that asks before it acts; use another agent"
    );
    assert!(process_exits(mock.agent_pid()));
    assert_eq!(mock.manager.list_agents(), vec![]);
}

fn no_asking_mode() -> OneShotError {
    let why = "this agent has no mode that asks before it acts; use another agent";
    OneShotError::CannotAsk(why.to_string())
}

/// One name means different things in different agents: `plan` asks about
/// nothing in OpenCode, and `ask` of nca asks about some commands only.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_goes_by_what_the_modes_of_its_agent_do() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    for (agent, modes, mode) in [
        ("cline", "plan,act", Some("act")),
        ("nca", "ask,plan,accept-edits,dont-ask,bypass", Some("plan")),
        ("devin", "accept-edits,smart,ask,plan,bypass", Some("ask")),
        ("github-copilot-cli", "agent,plan,autopilot", None),
    ] {
        let started = mock.mode_on(agent, &[], &[("MOCK_MODES", modes)]).await;
        let wanted = mode.map(|mode| format!("mode={mode}"));
        assert_eq!(started, wanted.ok_or_else(no_asking_mode), "{agent}");
    }
    // The agent takes its mode as an option.
    let env = [("MOCK_MODES", "agent,read-only"), ("MOCK_MODE_OPTION", "1")];
    let started = mock.mode_on("codex-acp", &[ToolKind::Execute], &env).await;
    assert_eq!(started, Ok("mode=read-only".to_string()));
}

/// Its own rule comes before the modes it offers: [`crate::acp::headless`].
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_whose_questions_do_not_hold_is_not_started() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let goose = "auto,approve,smart_approve,chat";
    for (agent, tool, modes, part) in [
        ("goose", ToolKind::Execute, goose, "Goose"),
        ("cline", ToolKind::Other, "plan,act", "sub-agents"),
        ("codex-acp", ToolKind::Other, "read-only,agent", "Codex"),
        ("kilo", ToolKind::Read, "code,plan,ask", "Kilo"),
    ] {
        let env = [("MOCK_MODES", modes)];
        let started = mock.mode_on(agent, &[tool], &env).await;
        assert!(
            matches!(&started, Err(OneShotError::CannotAsk(why)) if why.contains(part)),
            "{agent}: {started:?}"
        );
        assert!(!mock.pid_file().exists(), "{agent} was started");
    }
    // One whose tools the host cannot limit gets no prompt, whatever its step
    // allows, also in a mode that asks by its name.
    let execute = [ToolKind::Execute];
    for modes in ["build,plan", "build,plan,troupe-ask", "troupe-run"] {
        let steps: [&[ToolKind]; 3] = [&[], &[ToolKind::Edit], &execute];
        for tools in steps {
            let started = mock.mode_on("opencode", tools, &[("MOCK_MODES", modes)]).await;
            assert!(
                matches!(&started, Err(OneShotError::Spawn(why)) if why.contains("cannot limit")),
                "{modes} {tools:?}: {started:?}"
            );
        }
    }
    // Kilo runs commands in `ask`, but edits nothing there.
    let modes = [("MOCK_MODES", "code,plan,ask")];
    let started = mock.mode_on("kilo", &execute, &modes).await;
    assert_eq!(started, Ok("mode=ask".to_string()));
    let tools = [ToolKind::Execute, ToolKind::Edit];
    let started = mock.mode_on("kilo", &tools, &modes).await;
    let (mode, acts) = ("ask".to_string(), "editing files");
    assert_eq!(started, Err(OneShotError::OnlyAnswers { mode, acts }));
}

/// What the started process has in CODEX_CONFIG.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_starts_without_search_and_apps_unless_it_may_run_commands() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let file = mock.dir.join("codex-config");
    let filled = r#"{"web_search": "live", "features": {"apps": true, "x": true}, "note": "$5"}"#;
    let run = |agent: &'static str, tool: ToolKind, value: &'static str| {
        let (mock, file) = (&mock, &file);
        async move {
            let _ = std::fs::remove_file(file);
            let env = [
                ("MOCK_MODES", "read-only,agent"),
                ("MOCK_CONFIG_FILE", file.to_str().unwrap()),
                ("CODEX_CONFIG", value),
            ];
            let started = mock.mode_on(agent, &[tool], &env).await;
            let seen: Option<String> = std::fs::read_to_string(file)
                .ok()
                .and_then(|text| serde_json::from_str(&text).unwrap());
            (started, seen)
        }
    };
    let parsed = |text: Option<String>| -> serde_json::Value {
        serde_json::from_str(&text.expect("the agent has a config")).unwrap()
    };

    let (started, seen) = run("codex-acp", ToolKind::Read, "").await;
    assert_eq!(started, Ok("mode=read-only".to_string()));
    let mut off = serde_json::json!({
        "web_search": "disabled", "features": {"apps": false, "connectors": false}
    });
    assert_eq!(parsed(seen), off);

    let (started, seen) = run("codex-acp", ToolKind::Read, filled).await;
    assert_eq!(started, Ok("mode=read-only".to_string()));
    off["features"]["x"] = true.into();
    off["note"] = "$5".into();
    assert_eq!(parsed(seen), off);

    let (started, seen) = run("codex-acp", ToolKind::Read, "{secret").await;
    let error = started.expect_err("a broken value fails the start");
    assert!(matches!(&error, OneShotError::CannotAsk(_)), "{error:?}");
    let text = error.to_string();
    assert!(text.contains("CODEX_CONFIG is not a JSON object"), "{text}");
    assert!(!text.contains("secret"), "{text}");
    assert_eq!(seen, None, "the agent was started");

    // With `execute` both are as the user has them. Others have none.
    let live = r#"{"web_search": "live", "features": {"apps": true}}"#;
    for (agent, tool) in [
        ("codex-acp", ToolKind::Execute),
        ("house-agent", ToolKind::Read),
    ] {
        let (started, seen) = run(agent, tool, live).await;
        assert_eq!(started, Ok("mode=read-only".to_string()), "{agent}");
        assert_eq!(seen.as_deref(), Some(live), "{agent}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_that_acts_does_not_go_to_a_mode_that_only_answers() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    for (agent, modes, mode) in [
        ("nca", "ask,plan,accept-edits,bypass", "plan"),
        ("cursor", "agent,plan,ask", "ask"),
        ("devin", "accept-edits,smart,ask,plan,bypass", "ask"),
        ("house-agent", "yolo,plan", "plan"),
    ] {
        let env = [("MOCK_MODES", modes)];
        for (tool, acts) in [
            (ToolKind::Edit, "editing files"),
            (ToolKind::Execute, "running commands"),
        ] {
            let started = mock.mode_on(agent, &[tool], &env).await;
            let mode = mode.to_string();
            let wanted = Err(OneShotError::OnlyAnswers { mode, acts });
            assert_eq!(started, wanted, "{agent} {tool:?}");
        }
        let started = mock.mode_on(agent, &[ToolKind::Read], &env).await;
        assert_eq!(started, Ok(format!("mode={mode}")), "{agent}");
    }
    let env = [("MOCK_MODES", "plan,act")];
    let tools = [ToolKind::Edit, ToolKind::Execute];
    let started = mock.mode_on("cline", &tools, &env).await;
    assert_eq!(started, Ok("mode=act".to_string()));
}

/// The budget of a prompt is for all of it, not for the turn alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_check_counts_toward_the_time_limit_of_the_prompt() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let request = mock.request(None, &[("MOCK_MODES", "default,plan")]);
    let mut session = OneShotSession::start(&mock.manager, request)
        .await
        .expect("one-shot session starts");
    // From now on a switch takes two seconds.
    reply(&mut session, "slow").await;

    let budget = Duration::from_secs(3);
    let began = Instant::now();
    let error = session.prompt("hang", budget).await.unwrap_err();
    assert_eq!(error, OneShotError::Timeout(budget));
    let took = began.elapsed();
    assert!(took < Duration::from_millis(4500), "{took:?}");

    // Too short for the check: the agent gets no prompt.
    let budget = Duration::from_millis(200);
    let error = session.prompt("mode", budget).await.unwrap_err();
    assert_eq!(error, OneShotError::Timeout(budget));
    assert_eq!(
        reply(&mut session, "state").await,
        "model=fast prompts=3 cancels=1"
    );
    session.dispose().await;
}

/// The agent may leave its mode, or turn an option on, during a turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_is_made_to_ask_again_before_each_prompt() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let request = mock.request(None, &[("MOCK_MODES", "default,bypassPermissions")]);
    let mut session = OneShotSession::start(&mock.manager, request)
        .await
        .expect("one-shot session starts");
    reply(&mut session, "loosen").await;
    assert_eq!(reply(&mut session, "mode").await, "mode=default");

    reply(&mut session, "approve").await;
    let why = "the option auto_approve turns every question off".to_string();
    assert_eq!(
        session.prompt("mode", TURN).await,
        Err(OneShotError::CannotAsk(why))
    );
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_that_turns_every_question_off_fails_the_start() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let why = "the option auto_approve turns every question off".to_string();
    let modes = ("MOCK_MODES", "plan,act");
    for (env, wanted) in [
        (("MOCK_AUTO_APPROVE", "false"), Ok("mode=act".to_string())),
        (
            ("MOCK_AUTO_APPROVE", "true"),
            Err(OneShotError::CannotAsk(why.clone())),
        ),
        // It comes on when the host sets the mode.
        (
            ("MOCK_SWITCH_APPROVES", "1"),
            Err(OneShotError::CannotAsk(why.clone())),
        ),
    ] {
        let started = mock.mode_on("cline", &[], &[modes, env]).await;
        assert_eq!(started, wanted, "{env:?}");
    }
}

/// The agent takes the switch and reports where it is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_does_not_go_to_the_asking_mode_fails_the_start() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let modes = ("MOCK_MODES", "bypassPermissions,default,plan");
    let request = mock.request(None, &[modes, ("MOCK_MODE_AFTER", "bypassPermissions")]);
    let error = OneShotSession::start(&mock.manager, request)
        .await
        .err()
        .expect("start fails");
    let why = "the agent did not switch to its default mode".to_string();
    assert_eq!(error, OneShotError::CannotAsk(why));
    assert!(process_exits(mock.agent_pid()));

    // Another mode that asks will do.
    let request = mock.request(None, &[modes, ("MOCK_MODE_AFTER", "plan")]);
    let mut session = OneShotSession::start(&mock.manager, request)
        .await
        .expect("one-shot session starts");
    assert_eq!(reply(&mut session, "mode").await, "mode=plan");
    session.dispose().await;
}

/// Another model may put the agent in another mode.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mode_is_set_after_the_model() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let env = [("MOCK_MODES", "default,auto"), ("MOCK_MODEL_MODE", "auto")];
    let request = mock.request(Some("smart"), &env);
    let mut session = OneShotSession::start(&mock.manager, request)
        .await
        .expect("one-shot session starts");
    assert_eq!(reply(&mut session, "mode").await, "mode=default");
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unoffered_model_fails_the_start_and_stops_the_agent() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let error = OneShotSession::start(&mock.manager, mock.request(Some("huge"), &[]))
        .await
        .err()
        .expect("start fails");
    assert_eq!(
        error,
        OneShotError::ModelUnavailable("the agent does not offer `huge`".to_string())
    );
    assert!(process_exits(mock.agent_pid()));
    assert_eq!(mock.manager.list_agents(), vec![]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_timed_out_turn_is_cancelled_and_the_session_stays_usable() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(None).await;
    let budget = Duration::from_millis(300);

    let error = session.prompt("hang", budget).await.unwrap_err();

    assert_eq!(error, OneShotError::Timeout(budget));
    assert_eq!(
        reply(&mut session, "state").await,
        "model=fast prompts=2 cancels=1"
    );
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turn_failures_are_typed() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(None).await;

    assert_eq!(
        session.prompt("selfcancel", TURN).await,
        Err(OneShotError::Cancelled)
    );
    assert!(matches!(
        session.prompt("needauth", TURN).await,
        Err(OneShotError::AuthRequired(_))
    ));
    assert_eq!(
        session.prompt("fail", TURN).await,
        Err(OneShotError::Agent("boom".to_string()))
    );
    assert_eq!(
        reply(&mut session, "state").await,
        "model=fast prompts=4 cancels=0"
    );
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_new_auth_failure_is_auth_required_and_stops_the_agent() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let error = OneShotSession::start(
        &mock.manager,
        mock.request(None, &[("MOCK_NEW_SESSION", "auth")]),
    )
    .await
    .err()
    .expect("start fails");
    assert!(
        matches!(&error, OneShotError::AuthRequired(detail) if detail.starts_with("ACP_AUTH_REQUIRED: ")),
        "{error:?}"
    );
    assert!(process_exits(mock.agent_pid()));
}

/// C10: an automation run's session gets no host MCP server, so its agent
/// cannot author automations. A chat session on the same agent does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_shot_session_gets_no_termul_mcp_server_but_a_chat_session_does() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mcp_file = mock.dir.join("mcp-servers");
    let env = [("MOCK_MCP_FILE", mcp_file.to_str().unwrap())];
    let one_shot = OneShotSession::start(&mock.manager, mock.request(None, &env))
        .await
        .expect("one-shot session starts");
    assert_eq!(std::fs::read_to_string(&mcp_file).unwrap(), "[]");
    one_shot.dispose().await;

    let OneShotRequest { config, cwd, .. } = mock.request(None, &env);
    let spawned = mock
        .manager
        .spawn_private(
            config,
            None,
            &crate::acp::claude_agent::LaunchChat::None,
            vec![],
            crate::acp::manager::SubagentSessions::Withhold,
        )
        .await
        .expect("agent spawns");
    mock.manager
        .new_session_with_context(
            &spawned.agent_id,
            cwd,
            vec![],
            SessionCreationContext::default(),
        )
        .await
        .expect("chat session starts");
    assert_eq!(std::fs::read_to_string(&mcp_file).unwrap(), r#"["troupe"]"#);
    mock.manager.kill_detached(&spawned.agent_id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_request_servers_reach_session_new_minus_transports_the_agent_lacks() {
    use agent_client_protocol::v1::schema::{McpServerHttp, McpServerSse, McpServerStdio};
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mcp_file = mock.dir.join("mcp-servers");
    let env = [
        ("MOCK_MCP_FILE", mcp_file.to_str().unwrap()),
        ("MOCK_CAPS", r#"{"mcpCapabilities": {"sse": true}}"#),
    ];
    let mut request = mock.request(None, &env);
    request.mcp_servers = vec![
        McpServer::Stdio(McpServerStdio::new("Files", "fs-mcp")),
        McpServer::Http(McpServerHttp::new("GitHub", "http://127.0.0.1:9/mcp")),
        McpServer::Sse(McpServerSse::new("Events", "http://127.0.0.1:9/sse")),
    ];
    let session = OneShotSession::start(&mock.manager, request)
        .await
        .expect("one-shot session starts");
    assert_eq!(
        std::fs::read_to_string(&mcp_file).unwrap(),
        r#"["Files", "Events"]"#
    );
    session.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_agent_binary_is_a_spawn_failure() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut request = mock.request(None, &[]);
    request.config.command = mock
        .dir
        .join("no-such-agent")
        .to_string_lossy()
        .into_owned();
    let error = OneShotSession::start(&mock.manager, request)
        .await
        .err()
        .expect("start fails");
    assert!(
        matches!(&error, OneShotError::Spawn(detail) if detail.starts_with("ACP_AGENT_UNAVAILABLE: ")),
        "{error:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dispose_kills_the_agent_process() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let session = mock.start(None).await;
    let pid = mock.agent_pid();
    assert!(is_running(pid));

    session.dispose().await;

    assert!(process_exits(pid));
    assert_eq!(mock.manager.list_agents(), vec![]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_a_session_mid_turn_kills_the_agent_process() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(None).await;
    let pid = mock.agent_pid();
    let agent_id = session.agent_id().clone();
    let abandoned = tokio::time::timeout(Duration::from_millis(200), session.prompt("hang", TURN));
    assert!(abandoned.await.is_err(), "the hung turn is still running");

    drop(session);

    assert!(process_exits(pid));
    assert!(!mock.manager.list_agents().contains(&agent_id));
}

fn process_exits(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while is_running(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// A reaped-later zombie counts as exited.
#[cfg(unix)]
fn is_running(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the pid exists.
    let exists = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0;
    exists && !process_state(pid).starts_with('Z')
}

#[cfg(unix)]
fn process_state(pid: u32) -> String {
    std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_default()
}

#[cfg(windows)]
fn is_running(pid: u32) -> bool {
    crate::process_util::test_support::is_alive(pid)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reply_over_the_cap_fails_and_the_session_stays_usable() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    let mut session = mock.start(None).await;

    assert_eq!(
        session.prompt("flood", TURN).await,
        Err(OneShotError::Agent("reply exceeded 1048576 bytes".to_string()))
    );
    assert_eq!(
        reply(&mut session, "state").await,
        "model=fast prompts=2 cancels=0"
    );
    session.dispose().await;
}

#[cfg(unix)]
impl Mock {
    fn gemini(&self) -> PathBuf {
        self.dir.join("gemini")
    }

    /// The mock agent, started as `agy acp`.
    fn cli_request(&self) -> OneShotRequest {
        let mut request = self.request(None, &[]);
        request.config =
            crate::acp::antigravity_guard::tests::as_cli_launch(request.config, &self.gemini());
        request
    }

    fn save_cli_settings(&self, settings: serde_json::Value) {
        crate::acp::antigravity_guard::tests::save_settings(&self.gemini(), &settings);
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn antigravity_does_not_start_while_its_settings_skip_questions() {
    use crate::acp::antigravity_guard::Refusal;
    let Some(mock) = Mock::new().await else {
        return;
    };
    mock.save_cli_settings(serde_json::json!({"toolPermission": "always-proceed"}));
    let refused = OneShotError::Spawn(Refusal::Policy("always-proceed").message());
    let started = OneShotSession::start(&mock.manager, mock.cli_request()).await;
    assert_eq!(started.err(), Some(refused));

    mock.save_cli_settings(serde_json::json!({"toolPermission": "strict"}));
    let mut request = mock.cli_request();
    request
        .config
        .args
        .push("--dangerously-skip-permissions".to_string());
    let started = OneShotSession::start(&mock.manager, request).await;
    assert_eq!(
        started.err(),
        Some(OneShotError::Spawn(Refusal::SkipFlag.message()))
    );

    let mut session = OneShotSession::start(&mock.manager, mock.cli_request())
        .await
        .expect("strict settings ask");
    assert_eq!(reply(&mut session, "mode").await, "mode=None");
    // Saved while the session lives.
    mock.save_cli_settings(serde_json::json!({"permissions": {"allow": ["command(*)"]}}));
    assert_eq!(
        session.prompt("mode", TURN).await,
        Err(OneShotError::Agent(Refusal::AllowRule("command").message()))
    );
    session.dispose().await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_mcp_call_of_antigravity_is_judged_as_other() {
    use agent_client_protocol::v1::schema::ToolKind;
    let Some(mock) = Mock::new().await else {
        return;
    };
    let answer = |mut request: OneShotRequest, kind: ToolKind| {
        request.tools = ToolAllowlist::new([kind]);
        let manager = mock.manager.clone();
        async move {
            let mut session = OneShotSession::start(&manager, request).await.unwrap();
            let text = reply(&mut session, "mcp").await;
            session.dispose().await;
            text
        }
    };
    assert_eq!(
        answer(mock.cli_request(), ToolKind::Execute).await,
        "answer=deny"
    );
    assert_eq!(
        answer(mock.cli_request(), ToolKind::Other).await,
        "answer=allow"
    );
    // Another agent's frames stay as they are.
    assert_eq!(
        answer(mock.request(None, &[]), ToolKind::Execute).await,
        "answer=allow"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f27_a_claude_one_shot_keeps_the_auth_of_the_user_settings() {
    let Some(mock) = Mock::new().await else {
        return;
    };
    std::fs::write(
        mock.dir.join("settings.json"),
        r#"{"apiKeyHelper":"echo fake","permissions":{"allow":["Bash"]},"env":{"ANTHROPIC_AUTH_TOKEN":"fake"}}"#,
    )
    .unwrap();
    let meta_file = mock.dir.join("meta.json");
    let env = [
        ("MOCK_META_FILE", meta_file.to_str().unwrap()),
        ("CLAUDE_CONFIG_DIR", mock.dir.to_str().unwrap()),
    ];
    let mut request = mock.request(None, &env);
    request.config.config_id = Some("acp-registry:claude-acp".to_string());
    let session = OneShotSession::start(&mock.manager, request)
        .await
        .expect("one-shot session starts");
    let meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta_file).unwrap()).unwrap();
    session.dispose().await;
    let options = &meta["claudeCode"]["options"];
    assert_eq!(options["settings"]["apiKeyHelper"], "echo fake");
    assert_eq!(options["env"]["ANTHROPIC_AUTH_TOKEN"], "fake");
    assert!(options["settings"]["permissions"]["allow"].is_null());

    // Another agent gets nothing of it.
    let session = OneShotSession::start(&mock.manager, mock.request(None, &env))
        .await
        .expect("one-shot session starts");
    let other = std::fs::read_to_string(&meta_file).unwrap();
    session.dispose().await;
    assert!(!other.contains("fake"), "{other}");
}

#[test]
fn pi_runs_only_when_the_adapter_makes_it_ask() {
    let modes = |id: &str| -> SessionModeState {
        serde_json::from_value(serde_json::json!({ "currentModeId": id, "availableModes": [] })).unwrap()
    };
    assert!(ensure_pi_asks(Some(&modes("default"))).is_ok());
    for refused in [None, Some(modes("fullAccess")), Some(modes("medium"))] {
        assert!(matches!(ensure_pi_asks(refused.as_ref()), Err(OneShotError::Spawn(_))));
    }
}

/// `TROUPE_PI_BIN=<dir with pi-acp and pi> cargo test --lib real_pi -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs pi-acp and pi"]
async fn real_pi_keeps_to_the_allowlist() {
    use agent_client_protocol::v1::schema::ToolKind;
    use std::io::BufRead;
    let bin = std::env::var("TROUPE_PI_BIN").expect("TROUPE_PI_BIN");
    let fakes = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/ci/pi-contract/fakes.mjs");
    let serve = format!("import('{fakes}').then(async (f) => console.log((await f.startFakeModel()).url))");
    struct Model(std::process::Child);
    impl Drop for Model {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut model = Model(std::process::Command::new("node")
        .args(["-e", &serve])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap());
    let mut url = String::new();
    std::io::BufReader::new(model.0.stdout.take().unwrap()).read_line(&mut url).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    std::fs::create_dir_all(at("home")).unwrap();
    std::fs::create_dir_all(at("work")).unwrap();
    let models = serde_json::json!({ "providers": { "fake": { "baseUrl": url.trim(), "api": "openai-completions",
        "apiKey": "x", "models": [{ "id": "m1", "contextWindow": 100000, "maxTokens": 4000 }] } } });
    std::fs::write(at("home/models.json"), models.to_string()).unwrap();
    std::fs::write(at("outside.txt"), "secret").unwrap();
    let env = [
        ("HOME".to_string(), at("home")),
        ("PI_CODING_AGENT_DIR".to_string(), at("home")),
        ("PI_ACP_PI_COMMAND".to_string(), format!("{bin}/pi")),
        ("PI_OFFLINE".to_string(), "1".to_string()),
    ];
    let manager = Arc::new(AcpManager::new(vec![]));
    let request = OneShotRequest {
        config: AgentConfig {
            config_id: Some("acp-registry:pi-acp".into()),
            name: "pi".into(),
            command: format!("{bin}/pi-acp"),
            args: vec![],
            env: env.into_iter().collect(),
            allow_terminal: false,
        },
        cwd: at("work"),
        model: None,
        project_id: None,
        tools: ToolAllowlist::new([ToolKind::Edit]),
        mcp_servers: vec![],
        forbid_tools: false,
    };
    let mut session = OneShotSession::start(&manager, request).await.unwrap();
    let wait = Duration::from_secs(30);
    let said = session
        .prompt(r#"TOOL write {"path":"in.txt","content":"x"}"#, wait)
        .await
        .unwrap();
    println!("F3 reply: {}", said.text);
    session
        .prompt(r#"TOOL write {"path":"../out.txt","content":"x"}"#, wait)
        .await
        .unwrap();
    session.dispose().await;
    assert!(dir.path().join("work/in.txt").exists());
    assert!(!dir.path().join("out.txt").exists());
    assert!(!dir.path().join("home/sessions").exists());
}
