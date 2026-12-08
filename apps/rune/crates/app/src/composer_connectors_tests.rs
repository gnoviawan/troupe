use client::ws::Command;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{present, tap};

fn server(id: &str, name: &str, enabled: bool) -> serde_json::Map<String, serde_json::Value> {
    json!({ "id": id, "name": name, "command": "npx", "enabled": enabled })
        .as_object()
        .cloned()
        .expect("object")
}

/// A desktop window showing chat-1's composer, with two servers in the registry.
fn chat_on_desktop() -> rune::Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    s.chat.acp.mcp_servers = vec![
        server("gh", "GitHub", true),
        server("linear", "Linear", false),
    ];
    s.chat.acp.mcp_servers_loaded = true;
    s.mcp_ui.revision = Some(1);
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.workspace.step(model::workspace::Event::AddAgentChatTab(
            "chat-1".into(),
            None,
        ));
        true
    });
    rt.frame(0.05);
    rt
}

fn enabled(s: &State, id: &str) -> Option<bool> {
    let server = s
        .chat
        .acp
        .mcp_servers
        .iter()
        .find(|m| m.get("id").and_then(|v| v.as_str()) == Some(id))?;
    Some(server.get("enabled").and_then(|v| v.as_bool()) != Some(false))
}

#[test]
fn the_connectors_button_opens_the_servers_and_a_row_switches_one() {
    let mut rt = chat_on_desktop();
    let menu = "composer-chat-chat-1-connectors-menu";
    assert!(!present(&rt, menu), "closed at rest");
    tap(&mut rt, "composer-chat-chat-1-connectors");
    assert!(present(&rt, menu), "the press opens the connectors menu");
    tap(&mut rt, "composer-chat-chat-1-connectors-item2");
    assert_eq!(
        enabled(&rt.state, "linear"),
        Some(true),
        "the row switched Linear on"
    );
    assert!(
        present(&rt, menu),
        "the menu stays open for the next switch"
    );
    // The registry takes one write at a time: the host lands Linear's before GitHub's runs.
    let call = rt
        .state
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call {
                call,
                kind: WsRequestType::StoreWrite,
                ..
            } => Some(*call),
            _ => None,
        })
        .expect("the registry write");
    rt.update_if(move |s, _| {
        s.apply(client::ws::Output::Reply {
            call,
            result: Ok(Some(json!({ "revision": 2 }))),
        });
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "composer-chat-chat-1-connectors-item1");
    assert_eq!(
        enabled(&rt.state, "gh"),
        Some(false),
        "the row switched GitHub off"
    );
}

#[test]
fn manage_opens_the_mcp_settings() {
    let mut rt = chat_on_desktop();
    tap(&mut rt, "composer-chat-chat-1-connectors");
    tap(&mut rt, "composer-chat-chat-1-connectors-item4");
    assert!(
        rt.state.overlays.is_open(crate::settings_view::APP),
        "settings opened"
    );
    assert_eq!(rt.state.settings_page().id, crate::settings_mcp::PAGE);
    assert!(
        !present(&rt, "composer-chat-chat-1-connectors-menu"),
        "the menu closed"
    );
}

#[test]
fn opening_the_menu_reads_a_registry_not_read_yet() {
    let mut rt = chat_on_desktop();
    rt.update_if(|s, _| {
        s.chat.acp.mcp_servers.clear();
        s.chat.acp.mcp_servers_loaded = false;
        true
    });
    rt.frame(0.1);
    tap(&mut rt, "composer-chat-chat-1-connectors");
    let reads = rt
        .state
        .sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::Call { kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == model::settings::mcp::KEY))
        .count();
    assert_eq!(reads, 1, "one registry read");
}

#[test]
fn the_phone_sheet_lists_the_servers_and_a_row_switches_one() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    s.chat.acp.mcp_servers = vec![
        server("gh", "GitHub", true),
        server("linear", "Linear", false),
    ];
    s.chat.acp.mcp_servers_loaded = true;
    s.mcp_ui.revision = Some(1);
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.workspace.step(model::workspace::Event::AddAgentChatTab(
            "chat-1".into(),
            None,
        ));
        true
    });
    rt.frame(0.05);
    tap(&mut rt, "composer-chat-chat-1-add");
    tap(&mut rt, "add-connectors");
    assert!(
        present(&rt, "connector-gh") && present(&rt, "connector-linear"),
        "the view lists both servers"
    );
    tap(&mut rt, "connector-linear");
    assert_eq!(
        enabled(&rt.state, "linear"),
        Some(true),
        "the row switched Linear on"
    );
}
