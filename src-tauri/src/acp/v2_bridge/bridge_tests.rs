#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use super::{Bridge, FindProgram, Out};

fn initialized(name: &str) -> Value {
    json!({
        "protocolVersion": 2,
        "info": { "name": name, "version": "1.0.0" },
        "capabilities": {
            "session": {
                "prompt": { "image": {}, "audio": null },
                "mcp": { "stdio": {}, "http": {} },
                "delete": {},
                "systemPrompt": { "mode": { "override": {} } },
            },
            "auth": { "status": {} },
            "_meta": { "a": 1 },
        },
        "authMethods": [
            { "methodId": "key", "type": "agent", "name": "Key" },
            {
                "methodId": "cli", "type": "terminal", "name": "Terminal", "args": ["login"],
                "env": [{ "name": "LOGIN", "value": "1" }],
            },
        ],
        "_meta": { "sessionRead": { "supported": true } },
    })
}

fn bridge(name: &str) -> Bridge {
    Bridge::for_agent(&initialized(name), programs()).expect("a v2 agent")
}

/// A computer where `npx` is the only program, with a second one in `/own`.
fn programs() -> FindProgram {
    Arc::new(|name, path| {
        (name == "npx").then(|| PathBuf::from(path.unwrap_or("/usr/bin")).join("npx"))
    })
}

pub(super) const CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";

pub(super) fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn answer(id: u64, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub(super) fn update(session: &str, update: Value) -> Value {
    json!({
        "jsonrpc": "2.0", "method": "session/update",
        "params": { "sessionId": session, "update": update },
    })
}

fn mode_option(current: &str) -> Value {
    json!([{
        "configId": "how", "name": "Mode", "category": "mode", "type": "select",
        "currentValue": current,
        "options": [{ "groupId": "g", "name": "All", "options": [
            { "value": "ask", "name": "Ask", "description": "Asks" },
            { "value": "code", "name": "Code" },
        ] }],
    }])
}

/// A session `s` the host opened.
pub(super) fn opened(name: &str) -> Bridge {
    let mut bridge = bridge(name);
    bridge.host_says(request(
        1,
        "session/new",
        json!({ "cwd": "/w", "mcpServers": [] }),
    ));
    bridge.agent_says(answer(
        1,
        json!({ "sessionId": "s", "configOptions": mode_option("ask") }),
    ));
    bridge
}

#[test]
fn only_an_answer_of_protocol_2_makes_a_bridge() {
    for version in [json!(1), json!(3), json!("2"), json!(null)] {
        assert!(Bridge::for_agent(&json!({ "protocolVersion": version }), programs()).is_none());
    }
    assert!(Bridge::for_agent(&json!("no object"), programs()).is_none());
}

#[test]
fn the_offer_says_what_the_host_can_do_in_v2_words() {
    let offer = Bridge::offer(&json!({
        "protocolVersion": 1,
        "clientInfo": { "name": "troupe", "version": "1" },
        "clientCapabilities": {
            "fs": { "readTextFile": true, "writeTextFile": true },
            "terminal": false,
            "subagents": {},
            "auth": { "terminal": true, "gateway": {} },
            "session": { "configOptions": { "boolean": {} }, "promptSuggestions": {} },
            "elicitation": { "form": {}, "url": {} },
            "_meta": { "terminal_output_delta": true },
        },
    }));
    assert_eq!(
        offer,
        json!({
            "protocolVersion": 2,
            "info": { "name": "troupe", "version": "1" },
            "capabilities": {
                "auth": { "terminal": {}, "gateway": {} },
                "session": { "promptSuggestions": {} },
                "elicitation": { "form": {}, "url": {} },
                "_meta": { "terminal_output_delta": true },
            },
        })
    );
}

#[test]
fn the_host_reads_a_v1_agent() {
    let out = bridge("other").host_says(request(7, "initialize", json!({})));
    assert!(out.to_agent.is_empty());
    assert_eq!(
        out.to_host,
        [answer(
            7,
            json!({
                "protocolVersion": 1,
                "agentInfo": { "name": "other", "version": "1.0.0" },
                "agentCapabilities": {
                    "loadSession": true,
                    "promptCapabilities": { "image": true, "audio": false, "embeddedContext": false },
                    "mcpCapabilities": { "http": true, "sse": false },
                    "sessionCapabilities": {
                        "list": {}, "resume": {}, "close": {}, "delete": {},
                        "systemPrompt": { "mode": { "override": {} } },
                    },
                    "auth": { "status": {}, "logout": {} },
                    "_meta": { "a": 1 },
                },
                "authMethods": [
                    { "id": "key", "name": "Key" },
                    {
                        "id": "cli", "type": "terminal", "name": "Terminal", "args": ["login"],
                        "env": { "LOGIN": "1" },
                    },
                ],
                "_meta": { "sessionRead": { "supported": true } },
            })
        )]
    );
}

#[test]
fn a_load_is_a_resume_with_replay() {
    let params = json!({ "sessionId": "s", "cwd": "/w", "systemPrompt": { "mode": "append" } });
    let mut bridge = bridge("other");
    let out = bridge.host_says(request(1, "session/load", params.clone()));
    let mut asked = params.clone();
    asked["replayFrom"] = json!({ "type": "start" });
    assert_eq!(out, Out::agent(request(1, "session/resume", asked)));
    let said = json!({ "type": "text", "text": "hi" });
    let told = json!({
        "sessionUpdate": "user_message", "messageId": "m", "content": [said], "_meta": null,
    });
    let chunk = json!({ "sessionUpdate": "user_message_chunk", "messageId": "m", "content": said });
    assert_eq!(
        bridge.agent_says(update("s", told.clone())),
        [update("s", chunk)]
    );
    assert!(bridge
        .agent_says(update("s", json!({ "sessionUpdate": "replay_complete" })))
        .is_empty());
    assert!(
        bridge.agent_says(update("s", told.clone())).is_empty(),
        "live again"
    );

    let out = bridge.host_says(request(2, "session/resume", params.clone()));
    assert_eq!(out, Out::agent(request(2, "session/resume", params)));
    assert!(
        bridge.agent_says(update("s", told)).is_empty(),
        "no replay was asked for"
    );
}

#[test]
fn each_mcp_server_says_its_transport() {
    let stdio = json!({ "name": "a", "command": "/a", "args": [], "env": [] });
    let http = json!({ "type": "http", "name": "b", "url": "https://b", "headers": [] });
    let sse = json!({ "type": "sse", "name": "c", "url": "https://c", "headers": [] });
    let params = json!({ "cwd": "/w", "mcpServers": [stdio, http, sse] });
    let out = bridge("other").host_says(request(1, "session/new", params));
    let mut typed = stdio.clone();
    typed["type"] = json!("stdio");
    assert_eq!(
        out.to_agent[0]["params"]["mcpServers"],
        json!([typed, http])
    );
}

/// The agents refuse the whole session for a server they cannot take.
#[test]
fn an_mcp_server_the_agent_would_refuse_stays_out() {
    let stdio = |name: &str, command: &str| json!({ "name": name, "command": command, "args": [] });
    let http = |name: &str| json!({ "type": "http", "name": name, "url": "https://b" });
    let params = json!({ "cwd": "/w", "mcpServers": [
        stdio("lost", "no-such-program"),
        stdio("lost", "npx"),
        stdio("near", "./bin/serve"),
        http("lost"),
        http("far"),
        stdio("far", "npx"),
        { "name": "empty" },
    ] });
    for method in ["session/new", "session/load", "session/resume"] {
        let out = bridge("other").host_says(request(1, method, params.clone()));
        let servers = out.to_agent[0]["params"]["mcpServers"].as_array().unwrap();
        let taken: Vec<_> = servers
            .iter()
            .map(|server| (server["name"].as_str().unwrap(), server["command"].as_str()))
            .collect();
        let near = Path::new("/w").join("./bin/serve");
        assert_eq!(
            taken,
            [
                ("lost", Some("/usr/bin/npx")),
                ("near", near.to_str()),
                ("far", None),
            ],
            "{method}"
        );
    }
}

#[test]
fn a_program_is_looked_up_on_the_path_its_server_sets() {
    let server = json!({
        "name": "a", "command": "npx", "args": [],
        "env": [{ "name": "HOME", "value": "/h" }, { "name": "PATH", "value": "/own" }],
    });
    let params = json!({ "cwd": "/w", "mcpServers": [server] });
    let out = bridge("other").host_says(request(1, "session/new", params));
    let command = Path::new("/own").join("npx");
    assert_eq!(
        out.to_agent[0]["params"]["mcpServers"][0]["command"].as_str(),
        command.to_str()
    );
}

#[test]
fn a_session_opens_with_modes_and_its_commands() {
    let mut bridge = bridge("other");
    bridge.host_says(request(1, "session/new", json!({ "cwd": "/w" })));
    let commands = json!([
        { "type": "command", "name": "go", "description": "Go", "input": { "type": "text", "hint": "where" } },
        { "type": "command", "name": "stop", "description": "Stop", "input": null },
        { "type": "_vendor/menu", "name": "menu", "description": "Menu" },
    ]);
    let out = bridge.agent_says(answer(
        1,
        json!({
            "sessionId": "s", "configOptions": mode_option("ask"), "availableCommands": commands,
        }),
    ));
    let mut option = mode_option("ask")[0].clone();
    let fields = option.as_object_mut().unwrap();
    fields.remove("configId");
    fields.insert("id".to_owned(), json!("how"));
    let group = option["options"][0].as_object_mut().unwrap();
    group.remove("groupId");
    group.insert("group".to_owned(), json!("g"));
    assert_eq!(
        out,
        [
            answer(
                1,
                json!({
                    "sessionId": "s",
                    "configOptions": [option],
                    "modes": {
                        "currentModeId": "ask",
                        "availableModes": [
                            { "id": "ask", "name": "Ask", "description": "Asks" },
                            { "id": "code", "name": "Code" },
                        ],
                    },
                })
            ),
            update(
                "s",
                json!({
                    "sessionUpdate": "available_commands_update",
                    "availableCommands": [
                        { "name": "go", "description": "Go", "input": { "hint": "where" } },
                        { "name": "stop", "description": "Stop" },
                    ],
                })
            ),
        ]
    );
}

#[test]
fn a_mode_switch_sets_the_mode_option() {
    let mut bridge = opened("other");
    let switch = json!({ "sessionId": "s", "modeId": "code" });
    let out = bridge.host_says(request(2, "session/set_mode", switch));
    let set = json!({ "sessionId": "s", "configId": "how", "type": "id", "value": "code" });
    assert_eq!(
        out,
        Out::agent(request(2, "session/set_config_option", set))
    );
    let told = bridge.agent_says(answer(2, json!({ "configOptions": mode_option("code") })));
    assert_eq!(
        told[0],
        update(
            "s",
            json!({ "sessionUpdate": "current_mode_update", "currentModeId": "code" })
        )
    );
    assert_eq!(
        told[1]["params"]["update"]["sessionUpdate"],
        "config_option_update"
    );
    assert_eq!(told[2], answer(2, json!({})));

    let none = json!({ "sessionId": "unknown", "modeId": "code" });
    let out = bridge.host_says(request(3, "session/set_mode", none));
    assert!(out.to_agent.is_empty());
    assert_eq!(out.to_host[0]["error"]["code"], -32602);
}

#[test]
fn an_option_says_the_type_of_its_value() {
    let mut bridge = opened("other");
    for (value, kind) in [(json!("x"), "id"), (json!(true), "boolean")] {
        let params = json!({ "sessionId": "s", "configId": "c", "value": value });
        let out = bridge.host_says(request(2, "session/set_config_option", params));
        assert_eq!(out.to_agent[0]["params"]["type"], kind);
    }
}

#[test]
fn sign_in_uses_the_v2_methods() {
    let mut bridge = bridge("other");
    for (v1, v2) in [("authenticate", "auth/login"), ("logout", "auth/logout")] {
        let out = bridge.host_says(request(1, v1, json!({ "methodId": "key" })));
        assert_eq!(
            out,
            Out::agent(request(1, v2, json!({ "methodId": "key" })))
        );
    }
}

fn steer(id: u64) -> Value {
    let text = json!([{ "type": "text", "text": "also this" }]);
    let params = json!({ "sessionId": "s", "prompt": text });
    request(id, "_session/steering", params)
}

/// Claude at work on prompt 3.
fn claude_at_work() -> Bridge {
    let mut bridge = opened(CLAUDE);
    bridge.host_says(prompt(3));
    bridge.agent_says(answer(3, json!({ "messageId": "m3" })));
    bridge
}

fn prompt(id: u64) -> Value {
    let params = json!({ "sessionId": "s", "prompt": [] });
    request(id, "session/prompt", params)
}

/// Claude has no steering request on v2: a prompt sent while it works joins
/// that work.
#[test]
fn a_steer_of_claude_is_a_prompt_that_ends_nothing() {
    let mut bridge = opened(CLAUDE);
    let host = bridge.host_says(request(1, "initialize", json!({})));
    assert_eq!(
        host.to_host[0]["result"]["_meta"]["steering"]["supported"],
        true
    );
    let out = bridge.host_says(steer(2));
    assert!(out.to_agent.is_empty());
    assert_eq!(out.to_host[0]["result"]["outcome"], "promptRequired");

    let mut bridge = claude_at_work();
    let out = bridge.host_says(steer(4));
    assert!(out.to_host.is_empty(), "the agent may refuse it");
    assert_eq!(out.steer, Some(json!(4)));
    assert_eq!(out.to_agent[0]["method"], "session/prompt");
    let injected = [answer(4, json!({ "outcome": "injected" }))];
    assert_eq!(
        bridge.agent_says(answer(4, json!({ "messageId": "m4" }))),
        injected
    );
    assert!(bridge.steer_waited(&json!(4)).is_empty(), "answered once");
    let running = json!({ "sessionUpdate": "state_update", "state": "running" });
    assert!(bridge.agent_says(update("s", running)).is_empty());
    let idle =
        json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn" });
    assert_eq!(
        bridge.agent_says(update("s", idle)),
        [answer(3, json!({ "stopReason": "end_turn" }))]
    );
}

#[test]
fn a_refused_steer_is_an_error_for_the_host() {
    let refusal = json!({
        "jsonrpc": "2.0", "id": 4, "error": { "code": -32602, "message": "no" },
    });
    let mut bridge = claude_at_work();
    bridge.host_says(steer(4));
    assert_eq!(bridge.agent_says(refusal.clone()), [refusal]);
    assert!(bridge.steer_waited(&json!(4)).is_empty());
}

/// Claude answers a steer when its model reads it, which a long command can
/// put off for minutes.
#[test]
fn a_steer_without_an_answer_counts_as_taken() {
    let injected = [answer(4, json!({ "outcome": "injected" }))];
    let late = [
        answer(4, json!({ "messageId": "m4" })),
        json!({ "jsonrpc": "2.0", "id": 4, "error": { "code": -32800, "message": "stopped" } }),
    ];
    for late in late {
        let mut bridge = claude_at_work();
        bridge.host_says(steer(4));
        assert_eq!(bridge.steer_waited(&json!(4)), injected);
        assert!(bridge.steer_waited(&json!(4)).is_empty());
        assert!(bridge.agent_says(late).is_empty());
    }
}

#[test]
fn another_agent_gets_its_own_steering_request() {
    let mut bridge = opened("other");
    let steer = request(
        2,
        "_session/steering",
        json!({ "sessionId": "s", "prompt": [] }),
    );
    assert_eq!(bridge.host_says(steer.clone()), Out::agent(steer));
}

#[test]
fn a_closed_session_answers_its_prompt_first() {
    let mut bridge = opened("other");
    bridge.host_says(request(
        2,
        "session/prompt",
        json!({ "sessionId": "s", "prompt": [] }),
    ));
    bridge.host_says(request(3, "session/close", json!({ "sessionId": "s" })));
    assert_eq!(
        bridge.agent_says(answer(3, json!({}))),
        [
            answer(2, json!({ "stopReason": "cancelled" })),
            answer(3, json!({}))
        ]
    );
}

/// A close can fail and leave its prompt open. The chat that opens again must
/// not wait for it.
#[test]
fn a_session_that_opens_again_ends_the_prompt_it_held() {
    for method in ["session/load", "session/resume"] {
        let mut bridge = opened("other");
        bridge.host_says(prompt(2));
        bridge.host_says(request(3, "session/close", json!({ "sessionId": "s" })));
        let refused = json!({ "jsonrpc": "2.0", "id": 3, "error": { "code": 1, "message": "" } });
        bridge.agent_says(refused);
        let open = json!({ "sessionId": "s", "cwd": "/w" });
        let out = bridge.host_says(request(4, method, open));
        assert_eq!(
            out.to_host,
            [answer(2, json!({ "stopReason": "cancelled" }))],
            "{method}"
        );
        assert_eq!(out.to_agent.len(), 1);

        bridge.host_says(prompt(5));
        bridge.agent_says(answer(5, json!({ "messageId": "m" })));
        let state = |state: &str| json!({ "sessionUpdate": "state_update", "state": state });
        bridge.agent_says(update("s", state("running")));
        assert_eq!(
            bridge.agent_says(update("s", state("idle"))),
            [answer(5, json!({ "stopReason": "end_turn" }))]
        );
    }
}

#[test]
fn an_answer_that_is_no_object_does_not_stop_the_bridge() {
    let mut bridge = opened("other");
    bridge.host_says(request(
        2,
        "session/set_config_option",
        json!({ "sessionId": "s", "configId": "c", "value": "x" }),
    ));
    let told = bridge.agent_says(answer(2, json!("ok")));
    assert_eq!(told, [answer(2, json!({ "configOptions": [] }))]);
}
