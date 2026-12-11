//! The phone Add to chat sheet's Connectors row: it counts the registry's servers, so the
//! registry is read when the sheet opens instead of the row saying "None added" because the
//! read had not come back yet.

use client::ws::Command;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer::Host;

fn chat() -> (State, Host) {
    let mut s = crate::tests::loaded();
    s.install_new_chat("chat-1", "agent-1");
    (s, Host::Chat("chat-1".into()))
}

fn server(id: &str, name: &str, enabled: bool) -> serde_json::Map<String, serde_json::Value> {
    json!({ "id": id, "name": name, "command": "npx", "enabled": enabled }).as_object().cloned().expect("object")
}

#[test]
fn the_phone_add_sheet_reads_a_registry_not_read_yet() {
    let (mut s, host) = chat();
    assert!(!s.chat.acp.mcp_servers_loaded);
    s.sync.sent.clear();
    s.open_add_sheet(&host);
    assert!(s.overlays.is_open(super::ADD_SHEET));
    let reads = s
        .sync
        .sent
        .iter()
        .filter(|command| {
            matches!(command, Command::Call { kind: WsRequestType::StoreRead, payload, .. }
                if payload["key"] == model::settings::mcp::KEY)
        })
        .count();
    assert_eq!(reads, 1, "the + sheet reads the MCP registry before it describes the connectors");
}

#[test]
fn the_phone_add_sheet_counts_the_servers_it_has() {
    let (mut s, host) = chat();
    s.chat.acp.mcp_servers = vec![server("gh", "GitHub", false)];
    s.chat.acp.mcp_servers_loaded = true;
    s.open_add_sheet(&host);
    let rt = crate::tests::runtime_with(s, (390.0, 844.0));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        texts.iter().any(|t| t == "0 of 1 on"),
        "the Connectors row counts the one server instead of saying \"None added\": {texts:?}"
    );
}
