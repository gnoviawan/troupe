//! A launched chat starts with the MCP registry's enabled servers, as `startChat` and
//! `startQuickChat` leave `createSession`'s list to the registry.

use client::ws::{Command, Output};
use serde_json::{Map, Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::connectors::Footnote;

use crate::State;
use crate::composer::Host;
use crate::new_chat::QUICK;
use crate::tests::{read_reply, showing_alpha};

fn server(id: &str, name: &str, enabled: bool) -> Map<String, Value> {
    json!({ "id": id, "name": name, "command": "npx", "enabled": enabled }).as_object().cloned().expect("object")
}

/// Alpha shown, one agent read, and a registry with GitHub on and Linear off.
fn ready() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.agents_loaded(Some(json!([{ "id": "cfg-a", "name": "A", "command": "a" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "cfg-a", "mode": "acp" })));
    s.chat.acp.mcp_servers = vec![server("gh", "GitHub", true), server("linear", "Linear", false)];
    s.chat.acp.mcp_servers_loaded = true;
    s
}

fn launch(s: &mut State, project: &str, agent_id: &str) {
    if project == QUICK {
        s.open_new_quick_chat("test");
    } else {
        s.open_new_chat(None, None, "test");
    }
    let host = Host::Launcher(project.into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.launch_spawned(Ok(Some(json!({ "agentId": agent_id }))));
}

/// The newest `create_session` call: its id and payload.
fn create_call(s: &State) -> (u64, Value) {
    s.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::CreateSession, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .expect("a create_session")
}

fn create_payload(s: &State) -> Value {
    create_call(s).1
}

fn github() -> Value {
    json!([{ "type": "stdio", "name": "GitHub", "command": "npx", "args": [], "env": [] }])
}

#[test]
fn a_project_chat_starts_with_the_enabled_registry_servers() {
    let mut s = ready();
    launch(&mut s, "p-a", "agent-9");
    assert_eq!(create_payload(&s)["mcpServers"], github(), "GitHub goes; Linear, switched off, does not");
}

#[test]
fn a_quick_chat_starts_with_the_enabled_registry_servers() {
    let mut s = ready();
    launch(&mut s, QUICK, "agent-q");
    assert_eq!(create_payload(&s)["mcpServers"], github());
}

#[test]
fn a_launched_chat_runs_the_registry_list_until_the_list_changes() {
    let mut s = ready();
    launch(&mut s, "p-a", "agent-9");
    let (call, _) = create_call(&s);
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "sessionId": "chat-9" }))) });
    let chat = Host::Chat("chat-9".into());
    assert_eq!(s.chat.acp.registry_mcp_current("chat-9"), Some(true));
    assert_eq!(s.connectors(&chat).footnote, Footnote::None, "no Reload for the list it started with");
    s.chat.acp.mcp_servers[1].insert("enabled".into(), json!(true));
    assert_eq!(s.chat.acp.registry_mcp_current("chat-9"), Some(false), "Linear switched on after it started");
}
