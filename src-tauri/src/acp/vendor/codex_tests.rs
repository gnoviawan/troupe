use agent_client_protocol::v1::schema::{
    EnvVariable, McpServerStdio, RequestPermissionRequest, SessionNotification, ToolKind,
};

use super::super::{call, note, reply, Adapter, Setup, Vendor};
use super::*;
use crate::acp::session::{DriverState, ToolAllowlist};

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

struct Rig {
    adapter: Adapter,
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("home")).unwrap();
        std::fs::create_dir(dir.path().join("work")).unwrap();
        let home = dir.path().join("home").to_string_lossy().into_owned();
        let mut server = McpServer::Stdio(McpServerStdio::new("a", "a").env(vec![
            EnvVariable::new("CODEX_HOME", home),
            EnvVariable::new("CODEX_CONFIG", "{}"),
            EnvVariable::new("DISABLE_MCP_CONFIG_FILTERING", "false"),
        ]));
        let adapter = Setup::of(&config(Some(CODEX_ACP_CONFIG_ID), "a", &[]), false, true)
            .unwrap()
            .start(&mut server);
        let McpServer::Stdio(stdio) = server else {
            unreachable!()
        };
        let merged = stdio.env.iter().find(|v| v.name == "CODEX_CONFIG").unwrap();
        assert_eq!(merged.value, r#"{"thread_unload_delay_secs":0}"#);
        Self { adapter, dir }
    }

    fn cwd(&self) -> String {
        self.dir.path().join("work").to_string_lossy().into_owned()
    }

    fn host(&mut self, frame: Value) -> Value {
        let mut out = self.adapter.host_sent(frame);
        assert!(out.host.is_empty() && out.restart.is_none());
        assert_eq!(out.agent.len(), 1);
        out.agent.remove(0)
    }

    fn agent(&mut self, frame: Value) -> Value {
        let mut out = self.adapter.agent_sent(frame);
        assert!(out.agent.is_empty() && out.restart.is_none());
        assert_eq!(out.host.len(), 1);
        out.host.remove(0)
    }

    fn open(&mut self, servers: Value) -> Value {
        let params = json!({ "cwd": self.cwd(), "mcpServers": servers });
        let sent = self.host(call(json!(1), "session/new", params));
        self.agent(reply(json!(1), json!({ "sessionId": "s" })));
        sent["params"].clone()
    }

    fn update(&mut self, session: &str, update: Value) -> Value {
        let frame = self.agent(note(
            "session/update",
            json!({ "sessionId": session, "update": update }),
        ));
        serde_json::from_value::<SessionNotification>(frame["params"].clone()).unwrap();
        frame["params"]["update"].clone()
    }

    fn prompt(&mut self, words: &str) -> String {
        let params = json!({ "sessionId": "s", "prompt": [{ "type": "text", "text": words }] });
        let sent = self.host(call(json!(2), "session/prompt", params));
        sent["params"]["prompt"][0]["text"].as_str().unwrap().into()
    }
}

fn mcp_call(server: &str) -> Value {
    json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "kind": "execute",
        "title": format!("{server}: plan"), "status": "in_progress",
        "rawInput": { "server": server, "tool": "plan", "arguments": { "a": 1 } },
        "_meta": { "is_mcp_tool_call": true } })
}

fn approval() -> Value {
    call(
        json!(0),
        "session/request_permission",
        json!({ "sessionId": "s", "_meta": { "is_mcp_tool_approval": true },
            "toolCall": { "toolCallId": "c1", "kind": "execute", "status": "pending" },
            "options": [
                { "optionId": "allow_once", "name": "Allow", "kind": "allow_once" },
                { "optionId": "cancel", "name": "Cancel", "kind": "reject_once" }] }),
    )
}

fn host_server() -> Value {
    json!([{ "name": "troupe", "command": "/bin/troupe",
        "args": [crate::acp::host_mcp::CHILD_ARG], "env": [] }])
}

#[test]
fn codex_launches_are_recognized() {
    let of = |id, command, args: &[&str]| Vendor::of(&config(id, command, args));
    assert_eq!(
        of(Some("acp-registry:codex-acp"), "x", &[]),
        Some(Vendor::Codex)
    );
    for arg in [
        "@agentclientprotocol/codex-acp",
        "@agentclientprotocol/codex-acp@2.18.0",
        "--package=@agentclientprotocol/codex-acp@latest",
        "/opt/node_modules/@agentclientprotocol/codex-acp/dist/index.js",
        "/state/acp-registry-binaries/.codex-acp-npm/2.18.0/node_modules/@agentclientprotocol/codex-acp/dist/index.js",
        "C:\\npm\\node_modules\\@agentclientprotocol\\codex-acp\\dist\\index.js",
    ] {
        assert_eq!(of(None, "npx", &["-y", arg]), Some(Vendor::Codex), "{arg}");
    }
    let installed = "/state/acp-registry-binaries/.codex-acp-npm/2.18.0/node_modules/@agentclientprotocol/codex-acp/dist/index.js";
    assert_eq!(
        of(Some("acp-registry:codex-acp"), "node", &[installed]),
        Some(Vendor::Codex)
    );
    assert_eq!(of(None, "node", &[installed]), Some(Vendor::Codex));
    for arg in [
        "@zed-industries/codex-acp@0.9.0",
        "@agentclientprotocol/codex-acp-fork",
        "@agentclientprotocol/claude-agent-acp",
    ] {
        assert_eq!(of(None, "npx", &[arg]), None, "{arg}");
    }
}

#[cfg(unix)]
#[test]
fn browser_shim_events_go_straight_on() {
    struct Sink;
    impl crate::web::EventSink for Sink {
        fn emit(&self, _: &crate::web::sink::AcpEvent) {}
    }
    let sink: std::sync::Arc<dyn crate::web::EventSink> = std::sync::Arc::new(Sink);
    let setup = Setup::of(&config(Some(CODEX_ACP_CONFIG_ID), "a", &[]), false, true).unwrap();
    let sinks = setup.shim_sinks(std::slice::from_ref(&sink));
    assert!(std::sync::Arc::ptr_eq(&sinks[0], &sink));
}

#[test]
fn other_frames_pass_unchanged() {
    let mut rig = Rig::new();
    let update = |u: Value| note("session/update", json!({ "sessionId": "s", "update": u }));
    let init = call(json!(0), "initialize", json!({ "protocolVersion": 1 }));
    assert_eq!(rig.host(init.clone()), init);
    let bare = json!({ "jsonrpc": "2.0", "id": 7, "method": "logout" });
    assert_eq!(rig.host(bare.clone()), bare);
    for frame in [
        reply(
            json!(0),
            json!({ "protocolVersion": 1, "_meta": { "steering": { "supported": true } } }),
        ),
        reply(json!(7), json!({})),
        reply(json!("never-sent"), json!({ "x": 1 })),
        json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "parse" } }),
        fail(json!(8), -32003, "thread active writer"),
        note("quota/status_update", json!({ "pools": [] })),
        note("auth/status_update", json!({ "state": "authenticated" })),
        note("_auth/status_update", json!({ "authStatus": {} })),
        note("$/cancel_request", json!({ "requestId": 3 })),
        note("_future/thing", json!([1, 2])),
        json!({ "jsonrpc": "2.0", "method": "_future/bare" }),
        call(json!(4), "_future/ask", json!({ "a": 1 })),
        call(
            json!(5),
            "fs/read_text_file",
            json!({ "sessionId": "s", "path": "/a" }),
        ),
        call(
            json!(6),
            "elicitation/create",
            json!({ "sessionId": "s", "mode": "form",
            "message": "m", "requestedSchema": { "type": "object", "properties": {} } }),
        ),
        call(
            json!(9),
            "session/request_permission",
            json!({ "sessionId": "s",
            "toolCall": { "toolCallId": "x", "kind": "execute", "rawInput": { "command": "ls" } },
            "options": [] }),
        ),
        update(json!({ "sessionUpdate": "subagent_update", "sessionId": "kid" })),
        update(json!({ "sessionUpdate": "session_message", "content": [] })),
        update(json!({ "sessionUpdate": "future_update" })),
        update(
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "hi" } }),
        ),
        update(
            json!({ "sessionUpdate": "user_message_chunk", "content": { "type": "text", "text": "hi" } }),
        ),
        update(
            json!({ "sessionUpdate": "tool_call", "toolCallId": "x", "kind": "execute", "title": "ls" }),
        ),
        update(
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "x", "status": "completed" }),
        ),
        update(json!({ "sessionUpdate": "available_commands_update",
            "availableCommands": [{ "name": "plan", "description": "p" }] })),
        note("session/update", json!("odd")),
    ] {
        assert_eq!(rig.agent(frame.clone()), frame);
    }
    for frame in [
        reply(
            json!(6),
            json!({ "action": "accept", "content": { "a_custom": "b" } }),
        ),
        reply(json!(9), json!({ "outcome": { "outcome": "cancelled" } })),
        note("session/cancel", json!({ "sessionId": "s" })),
        note("$/cancel_request", json!({ "requestId": 2 })),
        call(
            json!(10),
            "session/prompt",
            json!({ "sessionId": "s", "prompt": [{ "type": "text", "text": "hi" }] }),
        ),
        call(json!(11), "_future/call", json!({ "sessionId": "s" })),
        call(json!(12), "session/close", json!({ "sessionId": "s" })),
    ] {
        assert_eq!(rig.host(frame.clone()), frame);
    }
    let open = call(
        json!(13),
        "session/new",
        json!({ "cwd": rig.cwd(), "mcpServers": host_server() }),
    );
    assert_eq!(rig.host(open.clone()), open);
}

#[test]
fn a_headless_allowlist_sees_mcp_approvals_as_other() {
    let mut rig = Rig::new();
    rig.open(json!([]));
    rig.update("s", mcp_call("docs"));
    let asked: RequestPermissionRequest =
        serde_json::from_value(rig.agent(approval())["params"].clone()).unwrap();
    assert_eq!(asked.tool_call.fields.title.as_deref(), Some("docs: plan"));
    let decide = |kind| {
        let mut state = DriverState::new();
        state.set_tool_allowlist("s".into(), ToolAllowlist::new([kind]));
        let decision = state
            .answer_permission("s", &asked.tool_call, &asked.options)
            .unwrap();
        assert_eq!(decision.kind, Some(ToolKind::Other));
        decision.allowed
    };
    assert!(decide(ToolKind::Other));
    assert!(!decide(ToolKind::Execute));
}

#[test]
fn steering_leaves_idle_input_with_the_host() {
    let mut rig = Rig::new();
    let mut steer = |id: i64, answer: Value| {
        let params = json!({ "sessionId": "s", "prompt": [{ "type": "text", "text": "x" }] });
        let sent = rig.host(call(json!(id), STEERING, params));
        assert_eq!(
            sent["params"]["_meta"],
            json!({ "steering": { "idleBehavior": "promptRequired" } })
        );
        rig.agent(answer)
    };
    let injected = reply(json!(1), json!({ "outcome": "injected" }));
    assert_eq!(steer(1, injected.clone()), injected);
    let idle = reply(
        json!(2),
        json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }),
    );
    assert_eq!(steer(2, idle.clone()), idle);
    let failed = steer(3, reply(json!(3), json!({ "outcome": "failed" })));
    assert_eq!(failed, fail(json!(3), INTERNAL, STEER_FAILED));
    let old = steer(4, reply(json!(4), json!({ "outcome": "startedNewTurn" })));
    assert_eq!(old["result"]["outcome"], "injected");
    let error = fail(json!(5), -32600, "no images");
    assert_eq!(steer(5, error.clone()), error);

    let sent = rig.host(call(
        json!(6),
        STEERING,
        json!({ "sessionId": "s", "prompt": [], "_meta": { "keep": 1 } }),
    ));
    assert_eq!(sent["params"]["_meta"]["keep"], 1);
}

#[test]
fn the_alias_holds_for_the_session_and_its_children() {
    let mut rig = Rig::new();
    std::fs::write(
        rig.dir.path().join("home/config.toml"),
        "[mcp_servers.troupe]\ncommand = \"x\"\n",
    )
    .unwrap();
    let sent = rig.open(host_server());
    assert_eq!(sent["mcpServers"][0]["name"], "troupe_host");
    assert_eq!(
        rig.prompt("(Use the browser tool from the troupe MCP server)"),
        "(Use the browser tool from the troupe_host MCP server)"
    );
    let seen = rig.update("s", mcp_call("troupe_host"));
    assert_eq!(seen["title"], "troupe: plan");
    assert_eq!(seen["rawInput"]["server"], "troupe");
    assert_eq!(
        rig.agent(approval())["params"]["toolCall"]["title"],
        "troupe: plan"
    );

    rig.agent(note(
        "session/update",
        json!({ "sessionId": "s", "update": { "sessionUpdate": "subagent_update", "sessionId": "kid" } }),
    ));
    assert_eq!(
        rig.update("kid", mcp_call("troupe"))["title"],
        "troupe-config: plan"
    );

    // A load replays before it answers.
    rig.host(call(
        json!(3),
        "session/load",
        json!({ "sessionId": "old", "cwd": rig.cwd(), "mcpServers": host_server() }),
    ));
    assert_eq!(
        rig.update("old", mcp_call("troupe_host"))["title"],
        "troupe: plan"
    );
    assert_eq!(
        rig.update("old", mcp_call("troupe"))["title"],
        "troupe-config: plan"
    );
}

#[test]
fn questions_outlive_their_turn_and_keep_their_id() {
    let mut rig = Rig::new();
    rig.open(json!([]));
    rig.prompt("go");
    let asked = call(
        json!(0),
        "elicitation/create",
        json!({ "sessionId": "s", "mode": "form", "message": "Which?",
            "_meta": { "codex": { "delivery": "async" } },
            "requestedSchema": { "type": "object", "properties": {
                "question_0": { "title": "Which?", "type": "string",
                    "_meta": { "codex": { "isOther": true, "isSecret": false } },
                    "oneOf": [{ "const": "A", "title": "A" }] },
                "question_0_note": { "type": "string",
                    "_meta": { "codex": { "questionId": "question_0", "role": "user_note" } } } } } }),
    );
    let shown = rig.agent(asked.clone());
    assert_eq!(shown["id"], 0);
    assert_eq!(shown["params"]["_meta"], asked["params"]["_meta"]);
    assert!(shown["params"]["requestedSchema"]["properties"]["question_0_custom"].is_object());
    rig.agent(reply(json!(2), json!({ "stopReason": "end_turn" })));
    let back = rig.host(reply(
        json!(0),
        json!({ "action": "accept", "content": { "question_0_custom": "B" } }),
    ));
    assert_eq!(
        back["result"]["content"],
        json!({ "question_0": "None of the above", "question_0_note": "B" })
    );
}

#[test]
fn skills_listed_before_the_session_opened_count() {
    let mut rig = Rig::new();
    let params = json!({ "cwd": rig.cwd(), "mcpServers": [] });
    rig.host(call(json!(1), "session/new", params));
    let listed = rig.update(
        "s",
        json!({ "sessionUpdate": "available_commands_update",
            "availableCommands": [{ "name": "$imagegen", "description": "Draw", "input": null }] }),
    );
    assert_eq!(listed["availableCommands"][0]["name"], "skill:imagegen");
    rig.agent(reply(json!(1), json!({ "sessionId": "s" })));
    assert_eq!(rig.prompt("/skill:imagegen a cat"), "$imagegen a cat");
    assert_eq!(rig.prompt("/skill:other"), "/skill:other");
    let steer =
        json!({ "sessionId": "s", "prompt": [{ "type": "text", "text": "/skill:imagegen" }] });
    let sent = rig.host(call(json!(3), STEERING, steer));
    assert_eq!(sent["params"]["prompt"][0]["text"], "$imagegen");
}

#[test]
fn lifecycle_and_sign_in_frames_pass_unchanged() {
    let mut rig = Rig::new();
    // Also where the host's server needs an alias.
    std::fs::write(
        rig.dir.path().join("home/config.toml"),
        "[mcp_servers.troupe]\ncommand = \"x\"\n",
    )
    .unwrap();
    let cwd = rig.cwd();
    let update = |u: Value| note("session/update", json!({ "sessionId": "s", "update": u }));
    let exchanges = [
        (
            call(
                json!(20),
                "initialize",
                json!({ "protocolVersion": 1, "clientCapabilities": {
                "session": { "cursors": {} }, "auth": { "_meta": { "gateway": true } } } }),
            ),
            reply(
                json!(20),
                json!({ "protocolVersion": 1,
                "_meta": { "sessionRead": { "supported": true } } }),
            ),
        ),
        (
            call(
                json!(21),
                "session/new",
                json!({ "cwd": cwd, "mcpServers": [],
                "_meta": { "codex": { "ephemeral": true } } }),
            ),
            reply(json!(21), json!({ "sessionId": "s" })),
        ),
        (
            call(
                json!(22),
                "_session/read",
                json!({ "sessionId": "old", "cwd": cwd,
                "replayFrom": { "type": "start" } }),
            ),
            reply(json!(22), json!({ "cursorId": "k1" })),
        ),
        (
            call(
                json!(23),
                "session/fork",
                json!({ "sessionId": "s", "cwd": cwd,
                "mcpServers": [], "cursorId": "k1" }),
            ),
            reply(json!(23), json!({ "sessionId": "forked" })),
        ),
        (
            call(json!(24), "session/options", json!({ "cwd": cwd })),
            reply(json!(24), json!({ "configOptions": [] })),
        ),
        (
            call(
                json!(25),
                "session/resume",
                json!({ "sessionId": "busy", "cwd": cwd, "mcpServers": [] }),
            ),
            json!({ "jsonrpc": "2.0", "id": 25, "error": { "code": -32600, "message": "in use",
                "data": { "reason": "thread_active_writer", "threadId": "busy" } } }),
        ),
    ];
    for (asked, answer) in exchanges {
        assert_eq!(rig.host(asked.clone()), asked);
        assert_eq!(rig.agent(answer.clone()), answer);
    }
    let meta = json!({ "codex": { "keep": [1, 2] } });
    for frame in [
        update(json!({ "sessionUpdate": "cursor_update", "cursorId": "k1",
            "capabilities": { "fork": {} }, "anchor": { "position": "before", "messageId": "m1" } })),
        update(json!({ "sessionUpdate": "subagent_update", "sessionId": "kid", "_meta": meta })),
        update(
            json!({ "sessionUpdate": "session_message", "messageId": "m2",
            "recipientSessionId": "s", "content": [], "_meta": meta }),
        ),
        update(
            json!({ "sessionUpdate": "tool_call", "toolCallId": "mcp_startup.docs.1",
            "kind": "other", "status": "failed", "title": "mcp__docs__startup" }),
        ),
    ] {
        assert_eq!(rig.agent(frame.clone()), frame);
    }
    let renamed = rig.update(
        "s",
        json!({ "sessionUpdate": "tool_call",
        "toolCallId": "mcp_startup.troupe_host.1", "kind": "other", "status": "failed",
        "title": "mcp__troupe_host__startup" }),
    );
    assert_eq!(renamed["toolCallId"], "mcp_startup.troupe_host.1");
    assert_eq!(renamed["title"], "mcp__troupe__startup");
}
