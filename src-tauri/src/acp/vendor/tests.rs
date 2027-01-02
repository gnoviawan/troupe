use agent_client_protocol::v1::schema::{
    CreateElicitationRequest, ElicitationMode, McpServerStdio, SessionNotification,
};

use super::*;

fn config(id: Option<&str>, command: &str, args: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: id.map(str::to_string),
        name: "a".into(),
        command: command.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

pub(super) struct Rig {
    adapter: Adapter,
    pub fx: Value,
    dir: tempfile::TempDir,
    pub sid: String,
}

impl Rig {
    pub fn new(vendor: &str, headless: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("work")).unwrap();
        let (fx, args): (&str, &[&str]) = if vendor == "cursor" {
            (include_str!("fixtures/cursor.json"), &["acp"])
        } else {
            (include_str!("fixtures/grok.json"), &["agent", "stdio"])
        };
        let fx: Value = serde_json::from_str(fx).unwrap();
        let data = dir.path().join("data").to_string_lossy().into_owned();
        let mut server = McpServer::Stdio(
            McpServerStdio::new("a", "a")
                .args(args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
                .env(vec![
                    EnvVariable::new("GROK_HOME", &data),
                    EnvVariable::new("CURSOR_DATA_DIR", &data),
                ]),
        );
        let setup = Setup::of(
            &config(Some(&format!("acp-registry:{vendor}")), "a", args),
            headless,
            true,
        )
        .unwrap();
        let mut rig = Self {
            adapter: setup.start(&mut server),
            sid: fx["session"]["sessionId"].as_str().unwrap().into(),
            fx,
            dir,
        };
        rig.host(1, "initialize", json!({ "protocolVersion": 1, "clientCapabilities": { "fs": { "readTextFile": true, "writeTextFile": true } } }));
        let mut init = rig.fx["initialize"].clone();
        if vendor == "cursor" && !headless {
            init["agentCapabilities"]["sessionCapabilities"]["subagents"] = json!({});
        }
        rig.agent(reply(json!(1), init));
        rig
    }

    pub fn cwd(&self) -> String {
        self.dir.path().join("work").to_string_lossy().into_owned()
    }

    pub fn host(&mut self, id: i64, method: &str, params: Value) -> Out {
        self.adapter.host_sent(call(json!(id), method, params))
    }

    pub fn agent(&mut self, frame: Value) -> Out {
        let out = self.adapter.agent_sent(frame);
        for frame in &out.host {
            check(frame);
        }
        out
    }

    /// Send `session/new` and get past a restart.
    fn try_open(&mut self, id: i64) -> Option<Restart> {
        let cwd = self.cwd();
        let out = self.host(id, "session/new", json!({ "cwd": cwd, "mcpServers": [] }));
        self.settle(out)
    }

    fn settle(&mut self, out: Out) -> Option<Restart> {
        if out.restart.is_some() {
            let init = self.fx["initialize"].clone();
            let next = self.agent(reply(out.agent[0]["id"].clone(), init));
            assert_eq!(next.agent.len(), 1);
        }
        out.restart
    }

    pub fn open(&mut self) -> Value {
        self.try_open(2);
        let session = self.fx["session"].clone();
        self.agent(reply(json!(2), session)).host.remove(0)["result"].clone()
    }

    pub fn prompt(&mut self, text: &str) -> Out {
        let sid = self.sid.clone();
        self.host(
            3,
            "session/prompt",
            json!({ "sessionId": sid, "prompt": [{ "type": "text", "text": text }] }),
        )
    }

    pub fn end(&mut self) -> Out {
        self.agent(reply(json!(3), json!({ "stopReason": "end_turn" })))
    }

    pub fn update(&mut self, update: Value) -> Vec<Value> {
        let sid = self.sid.clone();
        updates(self.agent(note(
            "session/update",
            json!({ "sessionId": sid, "update": update }),
        )))
    }

    pub fn ask(&mut self, method: &str, params: Value) -> Out {
        self.agent(call(json!(90), method, params))
    }

    fn answer(&mut self, asked: &Value, result: Value) -> Value {
        self.adapter
            .host_sent(reply(asked["id"].clone(), result))
            .agent
            .remove(0)
    }
}

pub(super) fn updates(out: Out) -> Vec<Value> {
    out.host
        .into_iter()
        .map(|f| f["params"]["update"].clone())
        .collect()
}

/// Everything the adapter hands the host is valid ACP.
fn check(frame: &Value) {
    let params = frame["params"].clone();
    match frame["method"].as_str() {
        Some("session/update") => {
            let kind = params["update"]["sessionUpdate"].as_str().unwrap();
            if !matches!(kind, "subagent_update" | "session_message") {
                serde_json::from_value::<SessionNotification>(params.clone())
                    .unwrap_or_else(|e| panic!("{e}: {params}"));
            }
        }
        Some("elicitation/create") => {
            let request: CreateElicitationRequest =
                serde_json::from_value(params.clone()).unwrap_or_else(|e| panic!("{e}: {params}"));
            if let ElicitationMode::Form(form) = &request.mode {
                let other = crate::acp::events::elicitation_allow_other(request.meta.as_ref());
                let fields = crate::acp::events::elicitation_fields(&form.requested_schema, other)
                    .unwrap_or_else(|| panic!("unreadable form: {params}"));
                assert_eq!(
                    fields.len(),
                    form.requested_schema.properties.len(),
                    "{params}"
                );
            }
        }
        _ => {}
    }
}

fn accept(content: Value) -> Value {
    json!({ "action": "accept", "content": content })
}

#[test]
fn vendors_are_known_by_id_or_command() {
    let of = |id, command, args: &[&str]| Vendor::of(&config(id, command, args));
    assert_eq!(
        of(Some("acp-registry:cursor"), "x", &[]),
        Some(Vendor::Cursor)
    );
    assert_eq!(
        of(None, "C:\\bin\\cursor-agent.cmd", &["acp"]),
        Some(Vendor::Cursor)
    );
    assert_eq!(
        of(
            None,
            "npx",
            &["-y", "@xai-official/grok@1.0.1", "agent", "stdio"]
        ),
        Some(Vendor::Grok)
    );
    assert_eq!(
        of(None, "/home/u/.grok/bin/grok", &["agent", "stdio"]),
        Some(Vendor::Grok)
    );
    assert_eq!(of(None, "grok", &["acp"]), None);
    assert_eq!(of(Some("acp-registry:codex-acp"), "codex-acp", &[]), None);
}

#[test]
fn launch_environment_is_adjusted() {
    let launch = |id: &str, command: &str, args: &[&str]| {
        let mut server = McpServer::Stdio(
            McpServerStdio::new("a", command)
                .args(args.iter().map(|a| a.to_string()).collect::<Vec<_>>()),
        );
        Setup::of(&config(Some(id), command, args), false, true)
            .unwrap()
            .start(&mut server);
        let McpServer::Stdio(stdio) = server else {
            unreachable!()
        };
        (
            stdio.args,
            stdio
                .env
                .into_iter()
                .map(|v| (v.name, v.value))
                .collect::<Vec<_>>(),
        )
    };
    let (args, env) = launch(
        "acp-registry:cursor",
        "/d/acp-registry-binaries/cursor/cursor-agent",
        &["acp"],
    );
    assert_eq!(args, ["--disable-auto-update", "acp"]);
    assert_eq!(
        env,
        [("CURSOR_AGENT_CLI_ASSUME_SSH".to_string(), "0".to_string())]
    );
    let (args, env) = launch(
        "acp-registry:grok-build",
        "npx",
        &["@xai-official/grok@1", "agent", "stdio"],
    );
    assert_eq!(args.len(), 3);
    assert_eq!(
        env,
        [("GROK_DISABLE_AUTOUPDATER".to_string(), "1".to_string())]
    );
}

#[test]
fn every_recorded_grok_frame_becomes_valid_acp() {
    let mut rig = Rig::new("grok-build", false);
    let opened = rig.open();
    serde_json::from_value::<agent_client_protocol::v1::schema::NewSessionResponse>(opened)
        .unwrap();
    for part in ["ask", "mcp", "sub", "bg", "plan"] {
        rig.prompt("go");
        for frame in rig.fx[part].as_array().unwrap().clone() {
            let out = rig.agent(frame);
            for asked in out
                .host
                .iter()
                .filter(|f| f["method"] == "elicitation/create")
            {
                rig.answer(asked, json!({ "action": "cancel" }));
            }
        }
        let result = rig.fx["prompt_result"].clone();
        let out = rig.agent(reply(json!(3), result));
        let last = out.host.last().unwrap();
        assert_eq!(last["result"]["usage"]["totalTokens"], 2460);
    }
}

#[test]
fn a_granted_folder_starts_cursor_with_trust() {
    let mut rig = Rig::new("cursor", false);
    let cwd = rig.cwd();
    // Trust nobody asked for is ignored.
    trust::grant(&cwd);
    let restart = rig.try_open(2).unwrap();
    assert_eq!(restart.args, ["--workspace", cwd.as_str(), "acp"]);
    let refusal = json!({ "jsonrpc": "2.0", "id": 2, "error": rig.fx["trust_error"] });
    let out = rig.agent(refusal.clone());
    assert!(out.host[0]["error"]["message"]
        .as_str()
        .unwrap()
        .starts_with(trust::REQUIRED));
    trust::grant(&cwd);
    let restart = rig.try_open(3).unwrap();
    assert_eq!(
        restart.args,
        ["--workspace", cwd.as_str(), "--trust", "acp"]
    );
    // A second refusal is not retried.
    let out = rig.agent(json!({ "jsonrpc": "2.0", "id": 3, "error": rig.fx["trust_error"] }));
    assert!(out.restart.is_none() && out.host.len() == 1);
}

#[test]
fn frames_wait_while_cursor_restarts() {
    let mut rig = Rig::new("cursor", false);
    let cwd = rig.cwd();
    let out = rig.host(2, "session/new", json!({ "cwd": cwd }));
    assert!(rig.host(3, "session/list", json!({})).agent.is_empty());
    let init = rig.fx["initialize"].clone();
    let next = rig.agent(reply(out.agent[0]["id"].clone(), init));
    assert_eq!(next.agent.len(), 2);
    assert!(next.host.is_empty());
}

fn worktree(root: &Path) -> (PathBuf, PathBuf) {
    let (main, tree) = (root.join("main"), root.join("tree"));
    let gitdir = main.join(".git/worktrees/tree");
    std::fs::create_dir_all(&gitdir).unwrap();
    std::fs::create_dir_all(tree.join("sub")).unwrap();
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
    std::fs::write(
        gitdir.join("gitdir"),
        format!("{}\n", tree.join(".git").display()),
    )
    .unwrap();
    std::fs::write(gitdir.join("commondir"), "../..\n").unwrap();
    (main.canonicalize().unwrap(), tree.canonicalize().unwrap())
}

#[test]
fn a_worktree_inherits_trust_only_from_its_real_repository() {
    let dir = tempfile::tempdir().unwrap();
    let (main, tree) = worktree(dir.path());
    assert_eq!(
        trust::main_checkout(&tree.join("sub")),
        Some(main.join("sub"))
    );
    let markers = trust::Markers::new(Some(dir.path().join("data")), None);
    assert!(!markers.implied(&tree));
    assert!(markers.write(&main));
    assert!(markers.implied(&tree));
    // A folder that only claims to be a worktree.
    let fake = dir.path().join("fake");
    std::fs::create_dir(&fake).unwrap();
    std::fs::copy(tree.join(".git"), fake.join(".git")).unwrap();
    assert!(!markers.implied(&fake));
}

#[test]
fn cursor_errors_in_text_fail_the_turn() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    let chunk = |t: &str| json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": t } });
    rig.prompt("go");
    assert!(rig.update(chunk("\n\nError: quoted")).is_empty());
    assert_eq!(
        rig.update(chunk(" and more")).len(),
        2,
        "text that goes on is no error"
    );
    rig.update(chunk("\n\nPlease sign in to continue"));
    assert_eq!(rig.end().host[0]["error"]["code"], AUTH_REQUIRED);
    rig.prompt("go");
    rig.update(chunk("\n\nUpgrade your plan to continue"));
    let out = rig.agent(reply(json!(3), json!({ "stopReason": "cancelled" })));
    assert_eq!(out.host.len(), 2);
}

#[test]
fn cursor_tool_output_is_readable() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    rig.prompt("go");
    let done = |output: Value| json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed", "rawOutput": output });
    let out = rig.update(done(json!({ "exitCode": 2, "stdout": "a", "stderr": "b" })));
    assert_eq!(out[0]["status"], "failed");
    assert_eq!(out[0]["content"][0]["content"]["text"], "a\nb");
    let out = rig.update(done(json!({ "exitCode": 0, "stdout": "a", "stderr": "" })));
    assert_eq!(out[0]["status"], "completed");
    assert!(out[0].get("content").is_none());

    std::fs::write(Path::new(&rig.cwd()).join("cat.png"), b"x").unwrap();
    let out = rig.ask(
        "cursor/generate_image",
        json!({ "toolCallId": "t", "description": "cat", "filePath": "cat.png" }),
    );
    assert_eq!(out.agent[0]["result"], json!({}));
    let media = &out.host[0]["params"]["update"]["content"][0]["content"];
    assert_eq!(media["mimeType"], "image/png");
    assert!(media["uri"].as_str().unwrap().starts_with("file://"));
}

#[test]
fn a_cursor_task_without_a_subagent_keeps_its_card() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    rig.prompt("go");
    let task = json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "title": "Task", "rawInput": { "_toolName": "task" } });
    assert!(rig.update(task).is_empty());
    let out = rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed", "rawOutput": { "error": "no" } }));
    assert_eq!(out.len(), 2);
    assert_eq!(out[1]["status"], "failed");
    assert_eq!(
        rig.ask("cursor/task", json!({ "toolCallId": "t" }))
            .host
            .len(),
        1
    );
}

#[test]
fn replayed_cursor_history_keeps_todos_and_tasks() {
    let mut rig = Rig::new("cursor", false);
    let (cwd, sid) = (rig.cwd(), rig.sid.clone());
    let out = rig.host(2, "session/load", json!({ "cwd": cwd, "sessionId": sid }));
    rig.settle(out);
    let todo = rig.fx["todo_call"].clone();
    assert_eq!(
        rig.update(todo)[0]["rawInput"]["todos"][0]["status"],
        "in_progress"
    );
    let spawned = rig.fx["subagent_spawned"].clone();
    assert!(rig.update(spawned).is_empty());
}

#[test]
fn headless_runs_keep_the_old_behavior() {
    let mut rig = Rig::new("cursor", true);
    rig.open();
    rig.prompt("go");
    let plan = rig.fx["create_plan"].clone();
    assert_eq!(
        rig.ask("cursor/create_plan", plan).host[0]["method"],
        "cursor/create_plan"
    );

    let mut rig = Rig::new("grok-build", true);
    let cwd = rig.cwd();
    let out = rig.host(2, "session/new", json!({ "cwd": cwd }));
    assert_eq!(out.agent[0]["params"]["_meta"]["yoloMode"], false);
    let session = rig.fx["session"].clone();
    assert!(rig.agent(reply(json!(2), session)).host[0]["result"]
        .get("modes")
        .is_none());
}

#[test]
fn cursor_question_answers_map_back() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    rig.prompt("go");
    let mut ask = rig.fx["ask_question"].clone();
    ask["questions"][0]["options"][1]["label"] = json!("Postgres");
    let asked = rig.ask("cursor/ask_question", ask.clone()).host.remove(0);
    let got = rig.answer(&asked, accept(json!({ "q00": "Postgres (2)" })));
    assert_eq!(
        got["result"]["outcome"]["answers"][0]["selectedOptionIds"],
        json!(["o2"])
    );
    let asked = rig.ask("cursor/ask_question", ask).host.remove(0);
    assert_eq!(
        rig.answer(&asked, accept(json!({})))["result"]["outcome"]["outcome"],
        "skipped"
    );
}

#[test]
fn grok_plan_verdicts_map_back() {
    let mut rig = Rig::new("grok-build", false);
    rig.open();
    rig.prompt("go");
    let params = json!({ "sessionId": rig.sid, "toolCallId": "c", "planContent": null });
    for (answer, want) in [
        (
            accept(json!({ "troupe_plan_review": "approve" })),
            "approved",
        ),
        (
            accept(json!({ "troupe_plan_review": "revise" })),
            "cancelled",
        ),
        (
            accept(json!({ "troupe_plan_review": "reject" })),
            "abandoned",
        ),
    ] {
        // Also without the leading underscore.
        let asked = rig
            .ask("x.ai/exit_plan_mode", params.clone())
            .host
            .remove(0);
        assert_eq!(rig.answer(&asked, answer)["result"]["outcome"], want);
    }
    let asked = rig.ask("_x.ai/exit_plan_mode", params).host.remove(0);
    assert!(rig.answer(&asked, json!({ "action": "cancel" }))["error"].is_object());
}

#[test]
fn grok_trust_waits_for_a_turn_and_asks_again_when_unanswered() {
    let mut rig = Rig::new("grok-build", false);
    rig.open();
    let frame = rig.fx["folder_trust"].clone();
    assert!(rig.agent(frame).host.is_empty());
    let asked = rig.prompt("go").host.remove(0);
    check(&asked);
    let out = rig
        .adapter
        .host_sent(reply(asked["id"].clone(), json!({ "action": "cancel" })));
    assert!(out.agent.is_empty());
    rig.end();
    let asked = rig.prompt("again").host.remove(0);
    // Other questions wait behind it.
    let plan = json!({ "sessionId": rig.sid, "toolCallId": "c", "planContent": "p" });
    assert!(rig
        .ask("_x.ai/exit_plan_mode", plan.clone())
        .host
        .is_empty());
    let out = rig
        .adapter
        .host_sent(reply(asked["id"].clone(), json!({ "action": "cancel" })));
    assert_eq!(out.agent[0]["id"], 90);
    let asked = rig.prompt("again").host.remove(0);
    assert!(rig.ask("_x.ai/exit_plan_mode", plan).host.is_empty());
    let out = rig
        .adapter
        .host_sent(reply(asked["id"].clone(), json!({ "action": "decline" })));
    assert_eq!(out.agent[0]["result"]["outcome"], "reject");
    assert_eq!(out.host[0]["method"], "elicitation/create");
}

#[test]
fn grok_mcp_elicitation_and_free_text_questions_pass() {
    let mut rig = Rig::new("grok-build", false);
    rig.open();
    rig.prompt("go");
    let sid = rig.sid.clone();
    let asked = rig
        .ask("_x.ai/mcp/elicit", json!({ "sessionId": sid, "toolCallId": "m", "serverName": "gh", "message": "Email?", "mode": "form",
            "requestedSchema": { "type": "object", "properties": { "email": { "type": "string" } } } }))
        .host
        .remove(0);
    assert_eq!(asked["params"]["message"], "gh: Email?");
    assert_eq!(
        rig.answer(&asked, accept(json!({ "email": "a@b" })))["result"],
        json!({ "outcome": "accept", "content": { "email": "a@b" } })
    );
    let asked = rig
        .ask("_x.ai/ask_user_question", json!({ "sessionId": sid, "toolCallId": "q", "questions": [{ "question": "Why?", "options": [] }] }))
        .host
        .remove(0);
    let got = rig.answer(&asked, accept(json!({ "q00_custom": "because" })));
    assert_eq!(got["result"]["annotations"]["Why?"]["notes"], "because");
}

#[test]
fn grok_steers_only_into_a_running_turn() {
    let mut rig = Rig::new("grok-build", false);
    rig.open();
    let steer = json!({ "sessionId": rig.sid, "prompt": [{ "type": "text", "text": "x" }] });
    assert_eq!(
        rig.host(5, "_session/steering", steer.clone()).host[0]["result"]["outcome"],
        "promptRequired"
    );
    rig.prompt("go");
    assert_eq!(
        rig.host(6, "_session/steering", steer).agent[0]["method"],
        "_x.ai/interject"
    );
}

#[test]
fn grok_modes_follow_the_config_and_the_saved_plan_mode() {
    use grok_modes::{configured, ALWAYS, ASK, AUTO};
    assert_eq!(
        configured("[ui]\npermission_mode = \"always-approve\" # x\n"),
        Some(ALWAYS)
    );
    assert_eq!(
        configured("[ui]\nyolo = true\npermission_mode='auto'"),
        Some(AUTO)
    );
    assert_eq!(configured("[ui]\nyolo = false"), Some(ASK));
    assert_eq!(configured("[other]\nyolo = true"), None);

    let mut rig = Rig::new("grok-build", false);
    let saved = rig.dir.path().join("data/sessions/x/grok-1");
    std::fs::create_dir_all(&saved).unwrap();
    std::fs::write(saved.join("plan_mode.json"), r#"{"state":"Active"}"#).unwrap();
    let cwd = rig.cwd();
    rig.host(
        2,
        "session/resume",
        json!({ "cwd": cwd, "sessionId": "grok-1" }),
    );
    let out = rig.agent(reply(json!(2), json!({})));
    assert_eq!(out.host[0]["result"]["modes"]["currentModeId"], "plan");
    let out = rig.agent(note(
        "_x.ai/sessions/changed",
        json!({ "upserted": [{ "sessionId": "grok-1", "yolo": true }] }),
    ));
    assert!(out.host.is_empty());
    let out =
        rig.update(json!({ "sessionUpdate": "current_mode_update", "currentModeId": "default" }));
    assert_eq!(out[0]["currentModeId"], ALWAYS);
}

#[test]
fn grok_output_and_media_are_shown() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("v.mp4");
    std::fs::write(&video, b"x").unwrap();
    let mut call =
        json!({ "status": "completed", "rawOutput": { "type": "ImageToVideo", "path": video } });
    grok_tools::show_output(&mut call, dir.path());
    assert_eq!(call["content"][0]["content"]["mimeType"], "video/mp4");
    let mut call = json!({ "status": "completed", "rawOutput": { "type": "ListDir", "Content": { "content": "- a" } } });
    grok_tools::show_output(&mut call, dir.path());
    assert_eq!(call["content"][0]["content"]["text"], "- a");
}

#[test]
fn known_skills_go_as_slash_commands() {
    let framed =
        "# Agent Skills\n\nreview: /s/.claude/skills/review/SKILL.md\n\n---\n\n(review) this";
    let run = |vendor, commands: &HashMap<String, Option<String>>, text: &str| {
        let mut params = json!({ "prompt": [{ "type": "text", "text": text }] });
        shared::native_skills(vendor, commands, &mut params);
        params["prompt"][0]["text"].as_str().unwrap().to_string()
    };
    let grok = HashMap::from([(
        "user:review".to_string(),
        Some("/s/.claude/skills/review/SKILL.md".to_string()),
    )]);
    assert_eq!(
        run(Vendor::Grok, &grok, framed),
        "/user:review (review) this"
    );
    let cursor = HashMap::from([("review".to_string(), None)]);
    assert_eq!(
        run(Vendor::Cursor, &cursor, framed),
        "/review (review) this"
    );
    assert_eq!(run(Vendor::Grok, &cursor, framed), framed);
    let elsewhere = framed.replace(".claude", ".gemini");
    assert_eq!(run(Vendor::Cursor, &cursor, &elsewhere), elsewhere);
    let two = framed.replace("\n\n---", "\nother: /o\n\n---");
    assert_eq!(run(Vendor::Cursor, &cursor, &two), two);
}

#[test]
fn only_recent_installed_clis_are_reused() {
    assert!(installed::usable(
        "grok-build",
        "grok 1.0.124 (ce1e116a083f)"
    ));
    assert!(!installed::usable("grok-build", "grok 0.9.0"));
    assert!(!installed::usable("grok-build", "2.0.0"));
    assert!(installed::usable("cursor", "2026.12.29-c9d2c23"));
    assert!(!installed::usable("cursor", "2025.09.12-abc"));
}

#[test]
fn a_quick_chat_folder_needs_no_question() {
    use crate::acp::quick_chat;
    let mut rig = Rig::new("cursor", false);
    let _root = quick_chat::set_quick_chat_root_for_test(rig.dir.path().join("quick"));
    let (_, dir) = quick_chat::prepare_new_chat_dir().unwrap();
    let out = rig.host(2, "session/new", json!({ "cwd": dir, "mcpServers": [] }));
    assert!(rig
        .settle(out)
        .unwrap()
        .args
        .contains(&"--trust".to_string()));
}

/// Nobody can answer a question about a folder they never chose, so the member
/// could not write a word.
#[test]
fn the_home_of_a_member_needs_no_question_but_a_folder_in_it_does() {
    let store = crate::crew::installed_for_test();
    let member = crate::crew::MemberId::parse("cursor-trust").unwrap();
    let home = store.homes().home_dir(&member);
    let inside = home.join("a-repository");
    std::fs::create_dir_all(&inside).unwrap();
    for (folder, trusted) in [(home, true), (inside, false)] {
        let mut rig = Rig::new("cursor", false);
        let out = rig.host(2, "session/new", json!({ "cwd": folder, "mcpServers": [] }));
        let args = rig.settle(out).unwrap().args;
        assert_eq!(args.contains(&"--trust".to_string()), trusted);
    }
}

#[test]
fn the_host_never_answers_a_question_by_itself() {
    use crate::acp::session::{DriverState, ToolAllowlist};
    let call = serde_json::from_value(json!({ "toolCallId": "t", "kind": "other" })).unwrap();
    let options = |no: &str| -> Vec<agent_client_protocol::v1::schema::PermissionOption> {
        serde_json::from_value(json!([
            { "optionId": "yes", "name": "Yes", "kind": "allow_once" },
            { "optionId": no, "name": "No", "kind": "reject_once" }]))
        .unwrap()
    };
    let (plain, question) = (options("no"), options("__ask_question_skip__"));
    let mut state = DriverState::new();
    state.auto_approve("child".into());
    assert!(state.auto_approval("child", &call, &plain).is_some());
    assert!(state.auto_approval("child", &call, &question).is_none());
    state.set_tool_allowlist(
        "run".into(),
        ToolAllowlist::new([agent_client_protocol::v1::schema::ToolKind::Other]),
    );
    let answer = |o: &[_]| {
        serde_json::to_value(state.answer_permission("run", &call, o).unwrap().outcome).unwrap()
            ["optionId"]
            .clone()
    };
    assert_eq!(answer(&plain), "yes");
    assert_eq!(answer(&question), "__ask_question_skip__");
}

#[test]
fn grok_folders_are_protected_and_hold_skills() {
    assert!(crate::acp::session::PROTECTED_DIRS.contains(&".grok"));
    let dir = tempfile::tempdir().unwrap();
    for (root, name) in [("home", "mine"), ("work", "ours")] {
        let skill = dir.path().join(root).join(".grok/skills").join(name);
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "body").unwrap();
    }
    let work = dir.path().join("work");
    let found = crate::skills::files::list_skill_files_with_roots(
        &[],
        Some(&dir.path().join("home")),
        None,
        work.to_str(),
    )
    .unwrap();
    for name in ["mine", "ours"] {
        assert!(found.iter().any(|s| s.name == name), "{name}");
    }
}

#[tokio::test]
async fn a_missing_file_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let request = agent_client_protocol::v1::schema::ReadTextFileRequest::new(
        "s",
        dir.path().join("none.txt"),
    );
    let error = crate::acp::client::handle_read_text_file(&request, None)
        .await
        .unwrap_err();
    assert_eq!(i32::from(error.code), -32002);
}

#[test]
fn a_session_without_questions_gets_the_request_as_it_came() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    rig.prompt("go");
    let plan = rig.fx["create_plan"].clone();
    let asked = rig.ask("cursor/create_plan", plan.clone()).host.remove(0);
    assert!(translated(asked["params"]["_meta"].as_object()));
    let out = rig
        .adapter
        .host_sent(fail(asked["id"].clone(), METHOD_NOT_FOUND, "no"));
    assert_eq!(out.host, [call(json!(90), "cursor/create_plan", plan)]);
}

#[test]
fn only_a_device_sign_in_replaces_the_browser_dialog() {
    #[derive(Default)]
    struct Seen(parking_lot::Mutex<usize>);
    impl crate::web::EventSink for Seen {
        fn emit(&self, _: &crate::web::sink::AcpEvent) {
            *self.0.lock() += 1;
        }
    }
    let seen = Arc::new(Seen::default());
    let mut rig = Rig::new("grok-build", false);
    let shim = rig.adapter.core.shim.clone();
    shim.0.lock().sinks = vec![seen.clone()];
    let event = crate::web::sink::AcpEvent {
        sid: None,
        type_: "acp:browser_open_request",
        payload: Value::Null,
    };
    for (mode, shown, passed) in [("device", 1, 0), ("loopback", 0, 1)] {
        let out = rig.host(7, "authenticate", json!({ "methodId": "grok.com" }));
        crate::web::EventSink::emit(shim.as_ref(), &event);
        let found = json!({ "auth_url": "https://accounts.x.ai/device", "mode": mode });
        let out = rig.agent(reply(out.agent[1]["id"].clone(), found));
        assert_eq!(out.host.len(), shown);
        rig.agent(reply(json!(7), json!({})));
        assert_eq!(*seen.0.lock(), passed);
    }
}

#[test]
fn trust_and_plan_approval_count_as_approvals() {
    assert!(approves(&json!({ "troupe_folder_trust": "trust" })));
    assert!(approves(&json!({ "troupe_plan_review": "approve" })));
    assert!(approves(&json!({ "troupe_folder_trust": " trust " })));
    assert!(approves(&json!({ "troupe_plan_review": "approve\n" })));
    assert!(!approves(&json!({ "troupe_plan_review": "reject" })));
    assert!(!approves(&Value::Null));
}

#[test]
fn asking_before_a_subagent_starts_keeps_one_card() {
    let mut rig = Rig::new("grok-build", false);
    rig.open();
    rig.prompt("go");
    let frames = rig.fx["sub"].as_array().unwrap().clone();
    for frame in &frames[..2] {
        assert!(rig.agent(frame.clone()).host.is_empty());
    }
    let ask =
        json!({ "sessionId": rig.sid, "toolCall": { "toolCallId": "call_8" }, "options": [] });
    let out = rig.ask("session/request_permission", ask);
    assert_eq!(out.host.len(), 1);
    assert_eq!(out.host[0]["params"]["toolCall"]["kind"], "other");
    let spawned = updates(rig.agent(frames[2].clone()));
    assert_eq!(spawned[0]["description"], "CHILDTASK go");
}
