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
    s.session.chat.acp.mcp_servers = vec![server("gh", "GitHub", true), server("linear", "Linear", false)];
    s.session.chat.acp.mcp_servers_loaded = true;
    s
}

fn launch(s: &mut State, project: &str, agent_id: &str) {
    launch_replying(s, project, json!({ "agentId": agent_id }));
}

/// A launch whose spawn reply is `spawned`: the agent's registration.
fn launch_replying(s: &mut State, project: &str, spawned: Value) {
    if project == QUICK {
        s.open_new_quick_chat("test");
    } else {
        s.open_new_chat(None, None, "test");
    }
    let host = Host::Launcher(project.into());
    s.draft_mut(&host).edit.insert("go");
    s.composer_send(&host);
    s.launch_spawned(Ok(Some(spawned)));
}

/// The newest `create_session` call: its id and payload.
fn create_call(s: &State) -> (u64, Value) {
    s.session.sync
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
    assert_eq!(s.session.chat.acp.registry_mcp_current("chat-9"), Some(true));
    assert_eq!(s.connectors(&chat).footnote, Footnote::None, "no Reload for the list it started with");
    s.session.chat.acp.mcp_servers[1].insert("enabled".into(), json!(true));
    assert_eq!(s.session.chat.acp.registry_mcp_current("chat-9"), Some(false), "Linear switched on after it started");
}

/// Alpha's registry with an HTTP server, Context7, switched on beside GitHub.
fn ready_with_http() -> State {
    let mut s = ready();
    let context7 = json!({ "id": "c7", "name": "Context7", "type": "http", "url": "https://mcp.example.test/mcp", "enabled": true });
    s.session.chat.acp.mcp_servers.push(context7.as_object().cloned().expect("object"));
    s
}

fn spawned_taking_http(http: bool) -> Value {
    json!({ "agentId": "agent-9", "capabilities": { "mcpCapabilities": { "http": http } } })
}

fn toasts(s: &State) -> Vec<(ui::overlay::ToastKind, String, Option<String>)> {
    s.toasts.visible().iter().map(|t| (t.kind, t.title.clone(), t.description.clone())).collect()
}

#[test]
fn a_launched_chat_warns_when_its_agent_cannot_take_an_http_server() {
    let mut s = ready_with_http();
    launch_replying(&mut s, "p-a", spawned_taking_http(false));
    assert_eq!(create_payload(&s)["mcpServers"], github(), "Context7 stays behind");
    assert_eq!(
        toasts(&s),
        vec![(
            ui::overlay::ToastKind::Warning,
            "Some MCP servers were skipped".to_owned(),
            Some("Context7 require HTTP or SSE support from this agent.".to_owned())
        )]
    );
}

#[test]
fn a_quick_chat_warns_when_its_agent_cannot_take_an_http_server() {
    let mut s = ready_with_http();
    launch_replying(&mut s, QUICK, spawned_taking_http(false));
    assert_eq!(
        toasts(&s),
        vec![(
            ui::overlay::ToastKind::Warning,
            "Some MCP servers were skipped".to_owned(),
            Some("Context7 require HTTP or SSE support from this agent.".to_owned())
        )]
    );
}

/// The warm prepare's `createSession` is the other path that picks the registry's servers: its
/// toast carries React's description too (`session.ts`'s `toast.warning(... description)`).
#[test]
fn a_warm_prepare_names_the_skipped_servers_in_the_toast_description() {
    let mut s = ready_with_http();
    s.session.composer.attach.shown.borrow_mut().push(Host::Launcher("p-a".into()));
    s.launcher_warm();
    let call = s
        .session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::SpawnAgent, .. } => Some(*call),
            _ => None,
        })
        .expect("the launcher's agent starts");
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "agentId": "agent-9", "capabilities": {} }))) });
    assert_eq!(
        toasts(&s),
        vec![(
            ui::overlay::ToastKind::Warning,
            "Some MCP servers were skipped".to_owned(),
            Some("Context7 require HTTP or SSE support from this agent.".to_owned())
        )],
        "the warm prepare says which servers it left behind"
    );
}

#[test]
fn a_launched_chat_whose_agent_takes_every_server_warns_of_none() {
    let mut s = ready_with_http();
    launch_replying(&mut s, "p-a", spawned_taking_http(true));
    let names: Vec<Value> = create_payload(&s)["mcpServers"].as_array().expect("servers").iter().map(|server| server["name"].clone()).collect();
    assert_eq!(names, vec![json!("GitHub"), json!("Context7")]);
    assert_eq!(toasts(&s), Vec::<(ui::overlay::ToastKind, String, Option<String>)>::new());
}

#[test]
fn a_launched_chat_records_how_many_servers_it_started_with() {
    let mut s = ready_with_http();
    launch_replying(&mut s, "p-a", spawned_taking_http(true));
    let (call, _) = create_call(&s);
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "sessionId": "chat-9" }))) });
    assert_eq!(s.session.chat.acp.sessions["chat-9"].rest["mcpServerCount"], json!(2));
}
