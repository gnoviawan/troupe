use super::*;
use crate::acp::session_trace::SIGNAL;
use agent_client_protocol::v1::schema::{
    CreateElicitationRequest, InitializeResponse, NewSessionResponse, RequestPermissionRequest,
    SessionNotification,
};

use super::super::pi_bridge::Sent;

struct Rig {
    pi: Pi,
    sent: Sent,
    dir: tempfile::TempDir,
    next: u64,
}

fn words(w: &str) -> Value {
    wire::block(w)
}

fn config(id: Option<&str>, command: &str, args: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: id.map(str::to_string),
        name: "pi".into(),
        command: command.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

fn host_server() -> Value {
    json!({ "name": "troupe", "command": "/bin/troupe",
        "args": [crate::acp::host_mcp::CHILD_ARG], "env": [] })
}

fn updates(out: &Out) -> Vec<Value> {
    out.host
        .iter()
        .filter(|f| f["method"] == "session/update")
        .map(|f| f["params"]["update"].clone())
        .collect()
}

fn trace_title(update: &Value) -> &str {
    update["_meta"][SIGNAL]["trace"]["title"]
        .as_str()
        .unwrap_or_default()
}

fn parses(out: &Out) {
    for frame in &out.host {
        let params = frame["params"].clone();
        match frame["method"].as_str() {
            Some("session/update") => {
                serde_json::from_value::<SessionNotification>(params).unwrap();
            }
            Some("session/request_permission") => {
                serde_json::from_value::<RequestPermissionRequest>(params).unwrap();
            }
            Some("elicitation/create") => {
                serde_json::from_value::<CreateElicitationRequest>(params).unwrap();
            }
            _ => {}
        }
    }
}

impl Rig {
    fn with(role: Role, bridged: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("work")).unwrap();
        std::fs::create_dir_all(dir.path().join("agent")).unwrap();
        let at = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let env = Env(HashMap::from([
            ("PI_CODING_AGENT_DIR".to_string(), at("agent")),
            ("HOME".to_string(), at("")),
            ("USERPROFILE".to_string(), at("")),
        ]));
        let (bridge, sent) = Bridge::fake();
        Self {
            pi: Pi::new(env, role, bridged.then_some(bridge)),
            sent,
            dir,
            next: 0,
        }
    }

    fn cwd(&self) -> String {
        self.dir.path().join("work").to_string_lossy().into_owned()
    }

    fn host(&mut self, method: &str, params: Value) -> (Value, Out) {
        self.next += 1;
        let id = json!(self.next);
        let out = self.pi.host_sent(call(id.clone(), method, params));
        parses(&out);
        (id, out)
    }

    fn answer(&mut self, id: Value, result: Value) -> Out {
        let out = self.pi.agent_sent(reply(id, result));
        parses(&out);
        out
    }

    fn error(&mut self, id: Value, code: i64, message: &str, data: Value) -> Out {
        let out = self
            .pi
            .agent_sent(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message, "data": data } }));
        parses(&out);
        out
    }

    fn update(&mut self, update: Value) -> Vec<Value> {
        let out = self.pi.agent_sent(note(
            "session/update",
            json!({ "sessionId": "s", "update": update }),
        ));
        parses(&out);
        updates(&out)
    }

    fn say(&mut self, said: &str) -> Vec<Value> {
        self.update(json!({ "sessionUpdate": "agent_message_chunk", "content": words(said) }))
    }

    fn hear(&mut self, conn: u64, body: Value) -> Out {
        let out = self.pi.heard(Heard { conn, body });
        parses(&out);
        out
    }

    fn last(&self) -> Value {
        self.sent.lock().last().unwrap().1.clone()
    }

    fn init(&mut self) -> Value {
        let (id, out) = self.host(
            "initialize",
            json!({ "protocolVersion": 1, "clientCapabilities": { "elicitation": { "form": {} } } }),
        );
        assert!(out.agent[0]["params"]["clientCapabilities"]["elicitation"].is_null());
        let out = self.answer(
            id,
            json!({ "protocolVersion": 1, "agentInfo": { "name": "pi-acp", "version": "0.0.36" },
                "agentCapabilities": { "loadSession": true, "sessionCapabilities": { "close": {} } } }),
        );
        let result = out.host[0]["result"].clone();
        serde_json::from_value::<InitializeResponse>(result.clone()).unwrap();
        result
    }

    fn open_with(&mut self, mut params: Value) -> Value {
        params["cwd"] = json!(self.cwd());
        let (id, out) = self.host("session/new", params);
        assert_eq!(out.agent[0]["params"]["mcpServers"], json!([]));
        assert!(out.agent[0]["params"]["systemPrompt"].is_null());
        if self.pi.bridge.is_some() {
            let cwd = self.cwd();
            self.hear(
                1,
                json!({ "t": "hello", "cwd": cwd, "file": null, "session": null }),
            );
            self.hear(1, json!({ "t": "bound", "session": "s" }));
        }
        let out = self.answer(
            id,
            json!({ "sessionId": "s",
                "modes": { "currentModeId": "medium", "availableModes": [{ "id": "medium", "name": "Thinking: medium" }] },
                "configOptions": [{ "id": "thought_level", "name": "Thinking", "category": "thought_level", "type": "select",
                    "currentValue": "medium", "options": [{ "value": "medium", "name": "Thinking: medium" }] }],
                "_meta": { "piAcp": { "startupInfo": "pi v1.12.0\n---\n" } } }),
        );
        let result = out.host[0]["result"].clone();
        serde_json::from_value::<NewSessionResponse>(result.clone()).unwrap();
        result
    }

    fn opened(role: Role, bridged: bool) -> Self {
        let mut rig = Self::with(role, bridged);
        rig.init();
        rig.open_with(json!({ "mcpServers": [] }));
        rig
    }

    fn prompt(&mut self, blocks: Value) -> (Value, Out) {
        self.host(
            "session/prompt",
            json!({ "sessionId": "s", "prompt": blocks }),
        )
    }
}

#[test]
fn pi_acp_is_known_by_id_and_by_package() {
    assert_eq!(
        Vendor::of(&config(Some("acp-registry:pi-acp"), "x", &[])),
        Some(Vendor::Pi)
    );
    assert!(launches(&config(None, "npx", &["-y", "pi-acp@0.0.36"])));
    assert!(launches(&config(None, "C:\\npm\\pi-acp.cmd", &[])));
    assert!(launches(&config(
        None,
        "node",
        &["/x/pi-acp/dist/index.js"]
    )));
    assert!(!launches(&config(None, "npx", &["oh-my-pi-acp"])));
    assert!(!launches(&config(None, "pi", &[])));
}

#[test]
fn a_bridged_pi_takes_mcp_servers_and_the_system_prompt() {
    let mut rig = Rig::with(Role::Chat, true);
    let init = rig.init();
    assert_eq!(init["_meta"][MARK]["bridged"], true);
    assert_eq!(init["agentCapabilities"]["mcpCapabilities"]["http"], true);
    assert!(init["agentCapabilities"]["sessionCapabilities"]["systemPrompt"].is_object());
    let opened = rig.open_with(json!({ "mcpServers": [host_server()],
        "systemPrompt": { "mode": "append", "content": [words("contract")] } }));
    assert_eq!(opened["modes"]["currentModeId"], FULL);
    assert_eq!(
        opened["modes"]["availableModes"].as_array().unwrap().len(),
        3
    );
    assert_eq!(opened["configOptions"][0]["options"][0]["name"], "Medium");
    let given = rig.last();
    assert_eq!(given["systemPrompt"], "contract");
    let server = &given["servers"][0]["config"];
    assert_eq!(server["exposure"], "deferred");
    assert_eq!(server["toolExposure"]["ask_user"], "direct");
    assert!(server["timeout"].as_u64().unwrap() > 3600);
}

#[test]
fn a_plain_pi_says_it_has_no_mcp_and_never_asks() {
    let mut rig = Rig::with(Role::Headless, false);
    let init = rig.init();
    assert_eq!(init["_meta"][MARK]["bridged"], false);
    assert_eq!(init["agentCapabilities"]["_meta"][NO_MCP_KEY], true);
    let opened = rig.open_with(json!({ "mcpServers": [host_server()] }));
    assert_eq!(opened["modes"]["currentModeId"], FULL);
    assert_eq!(
        opened["modes"]["availableModes"].as_array().unwrap().len(),
        1
    );
    let (_, out) = rig.host(
        "session/set_mode",
        json!({ "sessionId": "s", "modeId": ASK }),
    );
    assert!(out.host[0]["error"].is_object());
}

#[test]
fn modes_reach_the_launcher_and_old_levels_become_thinking() {
    let mut rig = Rig::opened(Role::Child, true);
    assert_eq!(rig.last()["mode"], ASK);
    let (_, out) = rig.host(
        "session/set_mode",
        json!({ "sessionId": "s", "modeId": EDITS }),
    );
    assert_eq!(rig.last(), json!({ "t": "mode", "mode": EDITS }));
    assert_eq!(out.host[0]["result"], json!({}));
    let (_, out) = rig.host(
        "session/set_mode",
        json!({ "sessionId": "s", "modeId": "high" }),
    );
    assert_eq!(out.agent[0]["method"], "session/set_config_option");
    assert_eq!(out.agent[0]["params"]["value"], "high");
    assert_eq!(updates(&out)[0]["currentModeId"], EDITS);
    // A process pi-acp starts again keeps the mode.
    let cwd = rig.cwd();
    rig.hear(1, json!({ "t": "gone" }));
    rig.hear(
        2,
        json!({ "t": "hello", "cwd": cwd, "file": "/f", "session": "s" }),
    );
    assert_eq!(rig.last()["mode"], EDITS);
    rig.hear(3, json!({ "t": "hello", "cwd": cwd, "file": null }));
    assert_eq!(rig.last()["t"], "refuse");
}

#[test]
fn a_one_shot_session_is_held_to_its_tools() {
    let mut rig = Rig::with(Role::Headless, true);
    rig.init();
    let opened = rig.open_with(json!({ "_meta": { "codex": { "ephemeral": true },
        "claudeCode": { "options": { "tools": ["Read", "Grep", "Glob"] } } } }));
    assert_eq!(opened["modes"]["currentModeId"], ASK);
    let given = rig.last();
    assert_eq!(given["strict"], true);
    assert_eq!(
        given["args"],
        json!([
            "--no-extensions",
            "--no-approve",
            "--tools",
            "read,grep,find,ls",
            "--no-session"
        ])
    );
    let (_, out) = rig.host(
        "session/set_mode",
        json!({ "sessionId": "s", "modeId": FULL }),
    );
    assert!(out.host[0]["error"].is_object());
    let out = rig.hear(1, json!({ "t": "ask", "q": 7, "op": "dialog", "dialog": { "method": "confirm", "title": "?" } }));
    assert!(out.host.is_empty());
    assert_eq!(rig.last(), json!({ "t": "answer", "q": 7 }));
}

#[test]
fn a_gate_asks_with_the_real_call() {
    let mut rig = Rig::opened(Role::Child, true);
    let out = rig.hear(
        1,
        json!({ "t": "ask", "q": 4, "op": "gate", "id": "call-1", "tool": "edit",
        "kind": "edit", "files": ["/w/a.rs"], "input": { "path": "a.rs" } }),
    );
    let asked = &out.host[0];
    let call = &asked["params"]["toolCall"];
    assert_eq!(
        (&call["toolCallId"], &call["kind"]),
        (&json!("call-1"), &json!("edit"))
    );
    assert_eq!(call["locations"][0]["path"], "/w/a.rs");
    rig.pi.host_sent(reply(
        asked["id"].clone(),
        json!({ "outcome": { "outcome": "selected", "optionId": "allow" } }),
    ));
    assert_eq!(rig.last(), json!({ "t": "answer", "q": 4, "allow": true }));

    rig.hear(1, json!({ "t": "ask", "q": 5, "op": "gate", "id": "c2", "tool": "bash", "kind": "execute", "input": { "command": "ls" } }));
    rig.pi
        .host_sent(note("session/cancel", json!({ "sessionId": "s" })));
    assert_eq!(rig.last(), json!({ "t": "answer", "q": 5 }));
}

#[test]
fn dialogs_become_forms() {
    let mut rig = Rig::opened(Role::Chat, true);
    let mut ask = |dialog: Value, content: Value| {
        let out = rig.hear(
            1,
            json!({ "t": "ask", "q": 1, "op": "dialog", "dialog": dialog }),
        );
        let asked = out.host[0].clone();
        assert_eq!(asked["method"], "elicitation/create");
        rig.pi.host_sent(reply(
            asked["id"].clone(),
            json!({ "action": "accept", "content": content }),
        ));
        (asked["params"].clone(), rig.last()["answer"].clone())
    };
    let (form, said) = ask(
        json!({ "method": "confirm", "title": "Delete?", "message": "All of it" }),
        json!({ "q00": "Yes" }),
    );
    assert_eq!(form["message"], "Delete?\n\nAll of it");
    assert_eq!(said, json!({ "confirmed": true }));
    let (_, said) = ask(
        json!({ "method": "select", "title": "Pick", "options": ["a", "b"] }),
        json!({ "q00": "b" }),
    );
    assert_eq!(said, json!({ "value": "b" }));
    let (_, said) = ask(
        json!({ "method": "input", "title": "Name" }),
        json!({ "answer": "Ada" }),
    );
    assert_eq!(said, json!({ "value": "Ada" }));
    let (_, said) = ask(
        json!({ "method": "editor", "title": "Edit", "prefill": "old" }),
        json!({}),
    );
    assert_eq!(said, json!({ "value": "old" }));
}

#[test]
fn a_dialog_without_forms_stays_a_question() {
    let mut rig = Rig::opened(Role::Child, true);
    let out = rig.hear(
        1,
        json!({ "t": "ask", "q": 1, "op": "dialog",
        "dialog": { "method": "select", "title": "Pick", "options": ["a", "b"] } }),
    );
    let out = rig
        .pi
        .host_sent(fail(out.host[0]["id"].clone(), -32601, "no"));
    parses(&out);
    let asked = &out.host[0];
    assert_eq!(asked["params"]["options"][2]["optionId"], pi_ask::QUESTION);
    rig.pi.host_sent(reply(
        asked["id"].clone(),
        json!({ "outcome": { "outcome": "selected", "optionId": "choice-1" } }),
    ));
    assert_eq!(rig.last()["answer"], json!({ "value": "b" }));

    let mut plain = Rig::opened(Role::Chat, false);
    let out = plain.pi.agent_sent(call(
        json!(90),
        "session/request_permission",
        json!({ "sessionId": "s",
        "toolCall": { "toolCallId": "pi-ui-1", "title": "Delete?", "kind": "other",
            "rawInput": { "method": "confirm", "title": "Delete?", "message": "All" } },
        "options": [{ "optionId": "yes", "name": "Yes", "kind": "allow_once" }] }),
    ));
    parses(&out);
    let params = &out.host[0]["params"];
    assert!(params["toolCall"]["rawInput"].is_null());
    assert_eq!(params["toolCall"]["content"][0]["content"]["text"], "All");
    assert_eq!(params["options"][1]["optionId"], pi_ask::QUESTION);
}

#[test]
fn the_banner_goes_and_shell_output_adds_up() {
    let mut rig = Rig::opened(Role::Chat, true);
    assert!(rig.say("pi v1.12.0\n---\n").is_empty());
    assert_eq!(rig.say("Hello").len(), 1);
    assert!(rig
        .update(json!({ "sessionUpdate": "current_mode_update", "currentModeId": "high" }))
        .is_empty());
    let first = rig.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "b", "title": "ls -l", "kind": "execute", "status": "pending" }));
    assert_eq!(first[0]["rawInput"]["command"], "ls -l");
    let piece = json!({ "terminal_id": "b", "data": "alpha\n" });
    let next = rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "b", "_meta": { "terminal_output": piece } }));
    assert_eq!(next[0]["_meta"], json!({ "terminal_output_delta": piece }));
}

#[test]
fn tool_calls_get_kinds_images_and_subagents() {
    let mut rig = Rig::opened(Role::Chat, true);
    let found = rig.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "g", "title": "grep", "kind": "other", "rawInput": { "pattern": "x" } }));
    assert_eq!(found[0]["kind"], "search");
    assert_eq!(found[0]["locations"][0]["path"], rig.cwd());
    rig.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "a", "title": "subagent", "kind": "other" }));
    let sub = rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "rawInput": { "agent": "scout", "task": "look" } }));
    assert_eq!(
        sub[0]["_meta"]["troupe/piSubagent"],
        json!({ "agent": "scout", "task": "look" })
    );
    let data = "A".repeat(70_000);
    let image = rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "i", "status": "completed",
        "rawOutput": { "content": [{ "type": "text", "text": "Read image" }, { "type": "image", "data": data, "mimeType": "image/png" }] } }));
    assert_eq!(
        image[0]["content"][1]["content"]["_meta"]["troupe/keepImage"],
        true
    );
    assert_eq!(
        image[0]["rawOutput"]["content"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn status_text_becomes_notices() {
    let mut rig = Rig::opened(Role::Chat, true);
    let (id, _) = rig.prompt(json!([words("go")]));
    let told = rig.update(
        json!({ "sessionUpdate": "agent_message_chunk", "content": words("Saved"),
        "_meta": { "piAcp": { "notify": { "level": "info" } } } }),
    );
    assert_eq!(trace_title(&told[0]), "Saved");
    let retry = rig.say("Retrying (attempt 1/3, waiting 2s)... overloaded");
    assert_eq!(retry[0]["_meta"]["opencode/retry"]["attempt"], 1);
    assert!(rig.say("Retry finished, resuming.")[0]["_meta"]["opencode/retry"].is_null());
    assert_eq!(
        rig.say("Context nearing limit, running automatic compaction...")
            .len(),
        1
    );
    let done =
        rig.say("Automatic compaction finished; context was summarized to continue the session.");
    assert_eq!(trace_title(&done[1]), "Context compacted automatically");
    rig.answer(id, json!({ "stopReason": "end_turn" }));

    let (id, out) = rig.prompt(json!([words("/compact"), words("context")]));
    assert_eq!(out.agent[0]["params"]["prompt"], json!([words("/compact")]));
    let out = rig.error(
        id,
        -32603,
        "Internal error: pi compact failed: Nothing to compact (session too small)",
        Value::Null,
    );
    assert!(updates(&out)
        .iter()
        .any(|u| trace_title(u).starts_with("Nothing to compact")));
    assert_eq!(out.host.last().unwrap()["result"]["stopReason"], "end_turn");

    let (id, out) = rig.prompt(json!([words("next")]));
    assert_eq!(out.agent[0]["params"]["prompt"][1]["text"], "\n\ncontext");
    rig.answer(id, json!({ "stopReason": "end_turn" }));
    rig.prompt(json!([words("/session")]));
    assert_eq!(
        rig.say("Session: s\nMessages: 2")[0]["content"]["text"],
        "Session: s  \nMessages: 2"
    );
}

#[test]
fn prompts_keep_blocks_apart_and_titles_clean() {
    let mut rig = Rig::opened(Role::Chat, true);
    let framed = "# Agent Skills\n\ndemo: /w/.claude/skills/demo/SKILL.md\n\n---\n\nFix the build";
    let (_, out) = rig.prompt(json!([
        words(framed),
        words("<termul-conversation id=\"1\">x</termul-conversation>")
    ]));
    let sent = out.agent[0]["params"]["prompt"].as_array().unwrap().clone();
    assert!(sent[1]["text"].as_str().unwrap().starts_with("\n\n<termul"));
    let made = wire::pi_title(&sent).unwrap();
    let shown = rig.update(json!({ "sessionUpdate": "session_info_update", "title": made }));
    assert_eq!(shown[0]["title"], "Fix the build");
    assert!(rig
        .update(
            json!({ "sessionUpdate": "session_info_update", "title": "# Conversation handoff ..." })
        )
        .is_empty());
    assert_eq!(
        rig.update(json!({ "sessionUpdate": "session_info_update", "title": "Mine" }))[0]["title"],
        "Mine"
    );
}

#[test]
fn a_skill_pi_loaded_goes_natively() {
    let mut rig = Rig::opened(Role::Chat, true);
    rig.update(json!({ "sessionUpdate": "available_commands_update",
        "availableCommands": [{ "name": "skill:demo", "description": "d" }] }));
    let (_, out) = rig.prompt(json!([words(
        "# Agent Skills\n\ndemo: /w/.agents/skills/demo/SKILL.md\n\n---\n\nrun it"
    )]));
    assert_eq!(
        out.agent[0]["params"]["prompt"][0]["text"],
        "/skill:demo run it"
    );
}

#[test]
fn a_steer_pi_does_not_take_goes_as_a_prompt() {
    let mut rig = Rig::opened(Role::Chat, true);
    let steer = |w: &str| json!({ "sessionId": "s", "prompt": [words(w)] });
    let (_, out) = rig.host("_session/steering", steer("more"));
    assert_eq!(out.host[0]["result"]["outcome"], "promptRequired");
    rig.prompt(json!([words("go")]));
    let (_, out) = rig.host("_session/steering", steer("/compact"));
    assert_eq!(out.host[0]["result"]["reason"], "commandNeedsTurn");
    let (id, out) = rig.host("_session/steering", steer("more"));
    assert_eq!(
        out.agent[0]["params"]["_meta"]["steering"]["idleBehavior"],
        "promptRequired"
    );
    assert_eq!(
        rig.answer(id, json!({ "outcome": "failed" })).host[0]["result"]["outcome"],
        "promptRequired"
    );
    let (id, _) = rig.host("_session/steering", steer("more"));
    assert_eq!(
        rig.answer(id, json!({ "outcome": "injected" })).host[0]["result"]["outcome"],
        "injected"
    );
}

#[test]
fn the_end_of_an_own_run_is_told_and_errors_read_well() {
    let mut rig = Rig::opened(Role::Chat, true);
    let idle = json!({ "sessionUpdate": "session_info_update", "_meta": { "piAcp": { "queueDepth": 0, "running": false } } });
    assert_eq!(rig.update(idle.clone())[0]["_meta"][SIGNAL]["ended"], true);
    let (id, _) = rig.prompt(json!([words("go")]));
    assert!(rig.update(idle).is_empty());
    let out = rig.error(id, -32603, "Internal error: overloaded", Value::Null);
    assert_eq!(out.host[0]["error"]["message"], "overloaded");
    let cwd = rig.cwd();
    let (id, _) = rig.host("session/load", json!({ "sessionId": "gone", "cwd": cwd }));
    let out = rig.error(
        id,
        -32602,
        "Invalid params",
        json!("Unknown sessionId: gone"),
    );
    assert_eq!(out.host[0]["error"]["code"], -32002);
}

#[test]
fn trust_is_asked_with_the_first_prompt() {
    let mut rig = Rig::with(Role::Chat, true);
    std::fs::create_dir_all(rig.dir.path().join("work/.pi/skills")).unwrap();
    rig.init();
    rig.open_with(json!({}));
    let (id, out) = rig.prompt(json!([words("go")]));
    assert!(out.agent.is_empty());
    assert_eq!(out.host[0]["params"]["_meta"][TRANSLATED], true);
    let out = rig
        .pi
        .host_sent(note("session/cancel", json!({ "sessionId": "s" })));
    assert_eq!(out.host[0], reply(id, json!({ "stopReason": "cancelled" })));

    let (_, out) = rig.prompt(json!([words("go")]));
    let out = rig.pi.host_sent(reply(
        out.host[0]["id"].clone(),
        json!({ "action": "accept", "content": { "troupe_folder_trust": "trust" } }),
    ));
    assert!(out.agent.is_empty());
    let job = rig.last();
    assert_eq!(
        (&job["trust"]["trusted"], &job["trust"]["remember"]),
        (&json!(true), &json!(true))
    );
    let out = rig.hear(1, json!({ "t": "reply", "q": job["q"], "commands": [{ "name": "skill:x", "source": "skill" }] }));
    assert_eq!(updates(&out)[0]["availableCommands"][0]["name"], "skill:x");
    assert_eq!(out.agent[0]["method"], "session/prompt");
}

/// Nobody is there to ask, and an extension would run with no question.
#[test]
fn what_runs_in_the_home_of_a_crew_member_stays_off_without_a_question() {
    let crew = crate::crew::installed_for_test();
    let id = crate::crew::MemberId::parse("trust-pi").unwrap();
    let home = crew.homes().home_dir(&id);
    std::fs::create_dir_all(home.join(".pi/extensions")).unwrap();
    let mut rig = Rig::with(Role::Chat, true);
    rig.init();
    let (id, _) = rig.host("session/new", json!({ "cwd": home, "mcpServers": [] }));
    rig.hear(
        1,
        json!({ "t": "hello", "cwd": home, "file": null, "session": null }),
    );
    let trust = &rig.last()["trust"];
    assert_eq!(
        (&trust["trusted"], &trust["remember"]),
        (&json!(false), &json!(false))
    );
    rig.hear(1, json!({ "t": "bound", "session": "s" }));
    rig.answer(id, json!({ "sessionId": "s" }));
    let (_, out) = rig.prompt(json!([words("go")]));
    assert!(out.host.iter().all(|f| f["method"] != "elicitation/create"));
    assert_eq!(out.agent[0]["method"], "session/prompt");
}

/// What the host puts before a text of another AI keeps it from being one of
/// Pi's commands, whatever stands around it.
#[test]
fn a_text_of_another_chat_is_no_command_of_pi() {
    let guard = "<<<TERMUL_READ_ONLY_GUARD>>>\nx\n<<<END_TERMUL_READ_ONLY_GUARD>>>";
    for said in [
        "/compact".to_string(),
        "/skill:demo go".to_string(),
        "# Agent Skills\n\ndemo: /w/.agents/skills/demo/SKILL.md\n\n---\n\ngo".to_string(),
        guard.to_string(),
    ] {
        let mut rig = Rig::opened(Role::Chat, true);
        rig.update(json!({ "sessionUpdate": "available_commands_update",
            "availableCommands": [{ "name": "skill:demo", "description": "d" }] }));
        let sent = format!("Another chat sent this:\n{said}");
        let (_, out) = rig.prompt(json!([words(&sent), words("/compact")]));
        let blocks = &out.agent[0]["params"]["prompt"];
        assert_eq!(blocks[0]["text"], sent);
        assert_eq!(blocks[1]["text"], "\n\n/compact");
    }
}

#[test]
fn saved_trust_counts_and_worktrees_inherit_it() {
    let rig = Rig::with(Role::Chat, true);
    let root = rig.dir.path().canonicalize().unwrap();
    let (main, tree) = (root.join("main"), root.join("tree"));
    let gitdir = main.join(".git/worktrees/tree");
    std::fs::create_dir_all(&gitdir).unwrap();
    for dir in [&main, &tree] {
        std::fs::create_dir_all(dir.join(".pi/extensions")).unwrap();
    }
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
    std::fs::write(
        gitdir.join("gitdir"),
        format!("{}\n", tree.join(".git").display()),
    )
    .unwrap();
    std::fs::write(gitdir.join("commondir"), "../..\n").unwrap();
    let env = &rig.pi.env;
    assert_eq!(pi_setup::trust(env, &main), Trust::Open);
    std::fs::write(
        root.join("agent/settings.json"),
        r#"{"defaultProjectTrust":"never"}"#,
    )
    .unwrap();
    assert_eq!(pi_setup::trust(env, &main), Trust::Settled);
    std::fs::write(
        root.join("agent/trust.json"),
        json!({ plain(&main): true }).to_string(),
    )
    .unwrap();
    assert_eq!(pi_setup::trust(env, &main), Trust::Settled);
    std::fs::remove_file(root.join("agent/settings.json")).unwrap();
    assert_eq!(pi_setup::trust(env, &tree), Trust::Inherited(true));
}

#[test]
fn server_values_stay_literal_and_names_stay_apart() {
    let rig = Rig::with(Role::Chat, true);
    std::fs::write(
        rig.dir.path().join("agent/mcp.json"),
        r#"{"mcpServers":{"troupe":{"command":"x"}}}"#,
    )
    .unwrap();
    let given = [
        host_server(),
        json!({ "type": "http", "name": "my docs", "url": "https://x", "headers": [{ "name": "A", "value": "!rm $HOME" }] }),
        json!({ "type": "sse", "name": "old", "url": "https://y", "headers": [] }),
    ];
    let (servers, host) = pi_setup::servers(&rig.pi.env, Path::new(&rig.cwd()), &given);
    assert!(host);
    assert_eq!(servers.len(), 2);
    assert_eq!(servers[0]["name"], "troupe-2");
    assert_eq!(servers[1]["name"], "my_docs");
    assert_eq!(servers[1]["config"]["headers"]["A"], "$!rm $$HOME");
}

#[test]
fn only_a_bare_version_is_pi() {
    assert_eq!(pi_setup::version_of("1.12.0\n"), Some((1, 12, 0)));
    assert_eq!(pi_setup::version_of("v0.99.1-beta"), Some((0, 99, 1)));
    assert_eq!(pi_setup::version_of("pi (cln) 1.3"), None);
    assert_eq!(pi_setup::version_of("3.14"), None);
}

#[test]
fn new_sessions_in_one_folder_start_one_by_one() {
    let mut rig = Rig::with(Role::Chat, true);
    let cwd = rig.cwd();
    let (_, one) = rig.host("session/new", json!({ "cwd": cwd }));
    let (two, out) = rig.host("session/new", json!({ "cwd": cwd }));
    assert_eq!(one.agent.len(), 1);
    assert!(out.agent.is_empty());
    let out = rig.hear(1, json!({ "t": "hello", "cwd": cwd, "file": null }));
    assert_eq!(out.agent[0]["id"], two);
}

#[test]
fn a_fork_reads_cursors_and_lets_go() {
    let mut rig = Rig::with(Role::Headless, true);
    rig.init();
    let cwd = rig.cwd();
    let side = |rig: &mut Rig, conn: u64, method: &str, extra: Value| {
        let mut params = json!({ "sessionId": "src", "cwd": cwd });
        params["cursorId"] = extra;
        let (id, out) = rig.host(method, params);
        let load = out.agent[0]["id"].clone();
        rig.hear(
            conn,
            json!({ "t": "hello", "cwd": cwd, "file": "/f", "session": "src" }),
        );
        let hidden = rig.pi.agent_sent(note(
            "session/update",
            json!({ "sessionId": "src",
            "update": { "sessionUpdate": "agent_message_chunk", "content": words("old") } }),
        ));
        assert!(hidden.host.is_empty());
        rig.pi.agent_sent(reply(load, json!({})));
        (id, rig.last())
    };
    let (id, job) = side(&mut rig, 1, "_session/read", Value::Null);
    assert_eq!(job["t"], "entries");
    let out = rig.pi.heard(Heard { conn: 1, body: json!({ "t": "reply", "q": job["q"], "entries": [
        { "id": "e1", "role": "user", "text": "one" }, { "id": "e2", "role": "assistant", "text": "two", "calls": ["c"] }] }) });
    let seen = updates(&out);
    assert_eq!(
        seen[1]["anchor"],
        json!({ "position": "before", "messageId": "e1" })
    );
    assert_eq!(seen[3]["toolCallId"], "c");
    assert_eq!(out.host.last().unwrap()["id"], id);
    assert_eq!(out.agent[0]["method"], "session/close");

    let (_, job) = side(&mut rig, 2, "session/fork", json!("e1"));
    assert_eq!(job["before"], "e1");
    assert_eq!(
        rig.sent.lock().last().unwrap().0,
        2,
        "the first launcher still closes"
    );
    let out = rig.hear(2, json!({ "t": "reply", "q": job["q"], "session": "new" }));
    assert_eq!(out.host[0]["result"]["sessionId"], "new");
    let (_, out) = rig.host("session/close", json!({ "sessionId": "new" }));
    assert!(out.agent.is_empty());
    rig.hear(2, json!({ "t": "gone" }));

    let (id, _) = side(&mut rig, 3, "session/fork", Value::Null);
    let out = rig.hear(3, json!({ "t": "gone" }));
    assert_eq!(out.host[0]["id"], id);
    assert!(out.host[0]["error"].is_object());
}

#[test]
fn the_sign_in_terminal_finds_the_same_pi() {
    let mut rig = Rig::with(Role::Chat, true);
    rig.pi.program = Some("/opt/pi".into());
    let (id, _) = rig.host(
        "initialize",
        json!({ "protocolVersion": 1, "clientCapabilities": {} }),
    );
    let out = rig.answer(id, json!({ "protocolVersion": 1, "agentCapabilities": {},
        "authMethods": [{ "id": "pi_terminal_login", "name": "Pi", "type": "terminal", "args": ["--terminal-login"], "env": {} }] }));
    let result = out.host[0]["result"].clone();
    assert_eq!(
        result["authMethods"][0]["env"]["PI_ACP_PI_COMMAND"],
        "/opt/pi"
    );
    serde_json::from_value::<InitializeResponse>(result).unwrap();
}

#[test]
fn a_session_that_opens_before_its_launcher_reports_keeps_it() {
    let mut rig = Rig::with(Role::Chat, true);
    let cwd = rig.cwd();
    let (id, _) = rig.host("session/new", json!({ "cwd": cwd }));
    rig.hear(1, json!({ "t": "hello", "cwd": cwd, "file": null }));
    rig.answer(id, json!({ "sessionId": "s" }));
    rig.host(
        "session/set_mode",
        json!({ "sessionId": "s", "modeId": ASK }),
    );
    assert_eq!(rig.last(), json!({ "t": "mode", "mode": ASK }));
}

#[test]
fn a_windows_shim_of_pi_runs_without_a_shell() {
    use super::super::pi_bridge::direct;
    let dir = tempfile::tempdir().unwrap();
    let shim = dir.path().join("pi.cmd");
    let node = Path::new("node");
    std::fs::create_dir(dir.path().join("pkg")).unwrap();
    std::fs::write(dir.path().join("pkg").join("cli.js"), "").unwrap();
    std::fs::write(dir.path().join("pi-launcher.js"), "").unwrap();
    let lead = |body: &str| {
        std::fs::write(&shim, body).unwrap();
        direct(node, &shim).map(|(program, lead)| {
            assert_eq!(program, "node");
            PathBuf::from(&lead[0])
        })
    };
    let npm = "@ECHO off\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\pkg\\cli.js\" %*\r\n";
    assert_eq!(lead(npm).unwrap(), dir.path().join("pkg").join("cli.js"));
    let pnpm = "@SETLOCAL\r\nIF EXIST \"%~dp0\\node.exe\" (\r\n  \"%~dp0\\node.exe\"  \"%~dp0\\pkg\\cli.js\" %*\r\n) ELSE (\r\n  @SET PATHEXT=%PATHEXT:;.JS;=;%\r\n  node  \"%~dp0\\pkg\\cli.js\" %*\r\n)\r\n";
    assert_eq!(lead(pnpm).unwrap(), dir.path().join("pkg").join("cli.js"));
    let own = "@ECHO off\r\n\"%node%\" \"%~dp0pi-launcher.js\" %*\r\nEXIT /B 0\r\n";
    assert_eq!(lead(own).unwrap(), dir.path().join("pi-launcher.js"));
    assert!(lead("@echo off\r\nother %*\r\n").is_err());
    let beside = dir.path().join("node.exe");
    std::fs::write(&beside, "").unwrap();
    std::fs::write(&shim, pnpm).unwrap();
    assert_eq!(PathBuf::from(direct(node, &shim).unwrap().0), beside);
    assert_eq!(lead(own).unwrap(), dir.path().join("pi-launcher.js"));
    assert_eq!(
        direct(node, Path::new("/bin/pi")).unwrap(),
        ("/bin/pi".into(), vec![])
    );
}
