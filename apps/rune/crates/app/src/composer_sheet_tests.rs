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
fn the_phone_add_sheet_does_not_read_twice_while_a_read_is_pending() {
    let (mut s, host) = chat();
    assert!(s.session.chat.acp.mcp_read_pending, "the connection's read is in flight");
    s.session.sync.sent.clear();
    s.open_add_sheet(&host);
    assert!(s.overlays.is_open(crate::composer_sheet::ADD_SHEET));
    let reads = s
        .session.sync
        .sent
        .iter()
        .filter(|command| {
            matches!(command, Command::Call { kind: WsRequestType::StoreRead, payload, .. }
                if payload["key"] == model::settings::mcp::KEY)
        })
        .count();
    assert_eq!(reads, 0, "a late second reply could replace an optimistic connector toggle");
}

#[test]
fn the_phone_add_sheet_retries_a_registry_read_that_failed() {
    let (mut s, host) = chat();
    // A failed (or dropped) read clears the in-flight guard and keeps the list unloaded.
    s.session.chat.acp.mcp_read_pending = false;
    s.session.chat.acp.mcp_servers_loaded = false;
    s.session.sync.sent.clear();
    s.open_add_sheet(&host);
    let reads = s
        .session.sync
        .sent
        .iter()
        .filter(|command| {
            matches!(command, Command::Call { kind: WsRequestType::StoreRead, payload, .. }
                if payload["key"] == model::settings::mcp::KEY)
        })
        .count();
    assert_eq!(reads, 1, "the + sheet asks again so its Connectors row can count the servers");
}

#[test]
fn the_phone_add_sheet_counts_the_servers_it_has() {
    let (mut s, host) = chat();
    s.session.chat.acp.mcp_servers = vec![server("gh", "GitHub", false)];
    s.session.chat.acp.mcp_servers_loaded = true;
    s.open_add_sheet(&host);
    let rt = crate::tests::runtime_with(s, (390.0, 844.0));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        texts.iter().any(|t| t == "0 of 1 on"),
        "the Connectors row counts the one server instead of saying \"None added\": {texts:?}"
    );
}

#[test]
fn a_sheet_rows_words_wrap_whole_on_the_smallest_phone() {
    const TITLE: &str = "Continue in another agent";
    const SUBTITLE: &str = "Hand this conversation to an agent on this computer";
    fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        let t = theme::tokens("termul", true);
        rune::col().w(320.0).child(crate::composer_sheet::sheet_row(t, "row", rune::row().size(32.0, 32.0), TITLE, SUBTITLE, true))
    }
    let mut rt = rune::Runtime::new((), view, (320.0, 400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let words = |words: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).expect("drawn");
    let (title, subtitle) = (words(TITLE), words(SUBTITLE));
    assert!(!title.text_cut && !subtitle.text_cut, "nothing is cut");
    assert!(subtitle.rect[3] > title.rect[3], "the subtitle takes a second line");
}

#[test]
fn a_new_connection_asks_again_for_a_registry_the_old_one_never_answered() {
    let (mut s, _) = chat();
    assert!(s.session.chat.acp.mcp_read_pending && !s.session.chat.acp.mcp_servers_loaded);
    s.session.sync.sent.clear();
    s.begin();
    let reads = s.session.sync.sent.iter().filter(|command| {
        matches!(command, Command::Call { kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == model::settings::mcp::KEY)
    });
    assert_eq!(reads.count(), 1);
}
