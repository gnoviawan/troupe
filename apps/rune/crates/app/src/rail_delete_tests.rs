//! Deleting and renaming quick chats from the rail, per React's surfaces: the desktop Quick
//! and Older chats rows delete one session under their own copy, the phone Recents sheet the
//! whole conversation, and a deleted quick chat leaves the quick chat view.

use client::ws::Command;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::new_chat::QuickView;
use crate::rail::*;
use crate::rail_delete::{DeleteScope, delete_copy, delete_scope};
use crate::tests::{present, runtime_at, tap};

fn calls(rt: &Runtime<State>, kind: WsRequestType) -> Vec<Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn chat(value: Value) -> model::chats::Chat {
    serde_json::from_value(value).expect("a chat")
}

fn quick_row(id: &str, from: Option<&str>) -> serde_json::Map<String, Value> {
    let mut row = json!({ "id": id, "projectId": "__unassigned__", "kind": "quick", "agentId": "agent-9", "createdAt": 1.0 });
    if let Some(from) = from {
        row["continuedFrom"] = json!(from);
    }
    let Value::Object(row) = row else { unreachable!() };
    row
}

/// The desktop rail with quick chat q1, which continues q0 after an agent switch. The agent
/// deletes no sessions, so each delete goes straight to the host's history.
fn switched_quick_chat() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.session.chats.list_mut().push(chat(json!({ "sessionId": "q1", "projectId": "__unassigned__", "kind": "quick", "title": "Scratch", "lastActivityAt": 0.0 })));
        *s.session.chat.acp.session_index = vec![quick_row("q0", None), quick_row("q1", Some("q0"))];
        s.session.chat.acp.agents.insert("agent-9".into(), json!({ "capabilities": { "sessionCapabilities": {} } }));
        true
    });
    rt.frame(0.016);
    rt
}

fn open_delete(rt: &mut Runtime<State>, id: &str) {
    let (x, y) = rt.find(&format!("rail-chat-{id}")).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
    let delete = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")))
        .find(|e| e.label.as_deref() == Some("Delete chat") || e.text.as_deref() == Some("Delete chat"))
        .and_then(|e| e.key)
        .expect("Delete chat");
    tap(rt, &delete);
    assert_eq!(rt.state.overlays.top(), Some(DELETE_CHAT));
}

/// The desktop rail after quick chat q0 ("switch test") was switched to q1 ("Untitled Chat").
/// React's Quick list (`rail-unassigned-chats`) keeps one row per session: it is not folded.
fn switched_quick_rows() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update_if(|s, _| {
        s.session.chats.list_mut().push(chat(json!({ "sessionId": "q0", "projectId": "__unassigned__", "kind": "quick", "title": "switch test", "lastActivityAt": 0.0 })));
        s.session.chats.list_mut().push(chat(json!({ "sessionId": "q1", "projectId": "__unassigned__", "kind": "quick", "title": "Untitled Chat", "continuedFrom": "q0", "lastActivityAt": 1.0 })));
        *s.session.chat.acp.session_index = vec![quick_row("q0", None), quick_row("q1", Some("q0"))];
        s.session.chat.acp.agents.insert("agent-9".into(), json!({ "capabilities": { "sessionCapabilities": {} } }));
        true
    });
    rt.frame(0.016);
    assert!(present(&rt, "rail-chat-q0") && present(&rt, "rail-chat-q1"), "one row per session");
    rt
}

/// Opens `id`'s row menu and taps its item reading `words`.
fn menu_item(rt: &mut Runtime<State>, id: &str, words: &str) {
    let (x, y) = rt.find(&format!("rail-chat-{id}")).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
    let item = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")))
        .find(|e| e.label.as_deref() == Some(words) || e.text.as_deref() == Some(words))
        .and_then(|e| e.key)
        .expect(words);
    tap(rt, &item);
}

#[test]
fn a_switched_quick_chats_own_row_deletes_its_own_session() {
    let mut rt = switched_quick_rows();
    open_delete(&mut rt, "q0");
    let shown = texts(&rt);
    assert!(
        shown.iter().any(|t| t == "Delete “switch test”?") && shown.iter().any(|t| t == "Files the agent created in this chat’s folder are deleted too."),
        "{shown:?}"
    );
    tap(&mut rt, "confirm");
    assert_eq!(calls(&rt, WsRequestType::DeleteSession), [json!({ "sessionId": "q0" })]);
}

#[test]
fn a_switched_quick_chats_own_row_copies_its_own_reference_and_id() {
    let mut rt = switched_quick_rows();
    let (x, y) = rt.find("rail-chat-q0").expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    let row = rt.state.menu_row().expect("the menu's row").into_owned();
    let reference = crate::rail_menus::chat_reference(&rt.state, &row);
    assert!(reference.starts_with("Troupe chat: switch test\nChat ID: q0\n"), "{reference}");
    rt.update(|s, _| s.close(CHAT_MENU));
    rt.frame(0.016);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    menu_item(&mut rt, "q0", "Copy chat ID");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("q0"));
    assert!(rt.state.toasts.visible().is_empty(), "a copy that worked raises no toast");
}

#[test]
fn a_switched_quick_chats_new_row_renames_from_its_own_title() {
    let mut rt = switched_quick_rows();
    menu_item(&mut rt, "q1", "Rename");
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(rt.state.rail.rename.as_ref().map(|r| r.edit.text.as_str()), Some("Untitled Chat"));
    assert!(!blur_tick(&mut rt), "a focused field saves nothing");
    rt.update(|_, tx| tx.blur());
    rt.frame(0.016);
    assert!(blur_tick(&mut rt), "focus leaving saves");
    assert!(calls(&rt, WsRequestType::RenameSession).is_empty(), "closing it unedited renames nothing");
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

#[test]
fn a_quick_chat_rail_row_deletes_only_its_own_session() {
    let mut rt = switched_quick_chat();
    open_delete(&mut rt, "q1");
    tap(&mut rt, "confirm");
    // React's unassigned rail calls `deleteHistorySession(id)`, not `deleteConversation`.
    assert_eq!(calls(&rt, WsRequestType::DeleteSession), [json!({ "sessionId": "q1" })]);
}

#[test]
fn the_phone_recents_sheet_still_deletes_the_whole_conversation() {
    let mut rt = switched_quick_chat();
    let q1 = rt.state.session.chats.get("q1").cloned().expect("q1");
    assert_eq!(delete_scope(&q1, true), DeleteScope::Conversation);
    rt.update_if(|s, _| {
        s.delete_chat("q1", DeleteScope::Conversation);
        true
    });
    assert_eq!(calls(&rt, WsRequestType::DeleteSession), [json!({ "sessionId": "q0" }), json!({ "sessionId": "q1" })]);
}

#[test]
fn the_quick_chat_confirm_asks_and_says_what_goes_with_it() {
    let mut rt = switched_quick_chat();
    open_delete(&mut rt, "q1");
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "Delete “Scratch”?"), "{shown:?}");
    assert!(
        shown.iter().any(|t| t == "Files the agent created in this chat’s folder are deleted too."),
        "{shown:?}"
    );
}

#[test]
fn each_kind_of_chat_reads_its_own_confirm() {
    let older = chat(json!({ "sessionId": "o1", "projectId": "__unassigned__", "title": "", "lastActivityAt": 0.0 }));
    assert_eq!(delete_scope(&older, false), DeleteScope::Older);
    assert_eq!(
        delete_copy(&older, DeleteScope::Older),
        ("Delete “Untitled Chat”?".to_owned(), "This removes the chat record. Files in the original folder are kept.")
    );
    let project = chat(json!({ "sessionId": "c1", "projectId": "p-a", "title": "Plan", "lastActivityAt": 0.0 }));
    assert_eq!(delete_scope(&project, false), DeleteScope::Conversation);
    assert_eq!(delete_copy(&project, DeleteScope::Conversation), ("Delete “Plan”?".to_owned(), "This cannot be undone."));
}

#[test]
fn deleting_the_open_quick_chat_leaves_the_quick_chat_view() {
    let mut rt = switched_quick_chat();
    rt.state.new_chat.quick = Some(QuickView::Chat("q1".into()));
    rt.frame(0.016);
    open_delete(&mut rt, "q1");
    tap(&mut rt, "confirm");
    assert_eq!(rt.state.new_chat.quick, None, "the quick view leaves at once, as React's confirm does");
}

#[test]
fn a_conversation_delete_leaves_the_view_of_any_session_folded_into_it() {
    let mut rt = switched_quick_chat();
    rt.state.new_chat.quick = Some(QuickView::Chat("q0".into()));
    rt.state.delete_chat("q1", DeleteScope::Conversation);
    assert_eq!(rt.state.new_chat.quick, None);
    // A single-session delete of another chat keeps the open one.
    rt.state.new_chat.quick = Some(QuickView::Chat("q0".into()));
    rt.state.delete_chat("q1", DeleteScope::Quick);
    assert_eq!(rt.state.new_chat.quick, Some(QuickView::Chat("q0".into())));
}

/// `poll`'s blur check, with the focus as the frame left it.
fn blur_tick(rt: &mut Runtime<State>) -> bool {
    let mut saved = false;
    rt.update(|s, tx| {
        let focused = tx.focused().map(str::to_owned);
        saved = s.chat_rename_blur_tick(focused.as_deref());
    });
    rt.frame(0.016);
    saved
}

#[test]
fn focus_leaving_the_quick_chat_rename_field_saves_it() {
    let mut rt = switched_quick_chat();
    rt.update(|s, tx| s.start_rename(Paint::Chat("q1".into()), tx));
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(present(&rt, crate::rail_forms::RENAME_FIELD));
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods::default() });
    for ch in "Plans".chars() {
        rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
    }
    rt.frame(0.016);
    assert!(!blur_tick(&mut rt), "a focused field saves nothing");
    rt.update(|_, tx| tx.blur());
    rt.frame(0.016);
    assert!(blur_tick(&mut rt), "focus leaving saves like Return");
    assert!(rt.state.rail.rename.is_none());
    assert_eq!(rt.state.session.chats.get("q1").map(|c| c.title.as_str()), Some("Plans"));
    assert_eq!(calls(&rt, WsRequestType::RenameSession), [json!({ "sessionId": "q1", "title": "Plans" })]);
}

#[test]
fn escape_then_blur_saves_nothing() {
    let mut rt = switched_quick_chat();
    rt.update(|s, tx| s.start_rename(Paint::Chat("q1".into()), tx));
    rt.frame(0.016);
    rt.frame(0.032);
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    rt.frame(0.016);
    blur_tick(&mut rt);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.016);
    assert!(!blur_tick(&mut rt));
    assert!(calls(&rt, WsRequestType::RenameSession).is_empty());
}

#[test]
fn an_index_reload_during_a_delete_the_host_refuses_keeps_the_row() {
    let mut rt = switched_quick_chat();
    open_delete(&mut rt, "q1");
    tap(&mut rt, "confirm");
    let call = rt
        .state
        .session.sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::Call { call, kind: WsRequestType::DeleteSession, .. } => Some(*call),
            _ => None,
        })
        .expect("the history delete");
    // An index reload closes the chat's tab while the delete is in flight.
    rt.update_if(|s, _| {
        s.run_agent_command(model::acp::Effect::CloseChatTab { session_id: "q1".into() });
        true
    });
    rt.frame(0.016);
    assert!(present(&rt, "rail-chat-q1"), "a tab close is not the host's answer");
    assert_eq!(rt.state.rail.deleting.get("q1"), Some(&1), "the delete is still pending");
    rt.update_if(|s, _| {
        let refused = troupe_protocol::ws::WsError { code: "FAILED".into(), message: "disk full".into(), details: None };
        s.apply(client::ws::Output::Reply { call, result: Err(refused) });
        true
    });
    rt.frame(0.016);
    assert!(present(&rt, "rail-chat-q1"), "the refused delete keeps the row to retry from");
    assert!(rt.state.rail.deleting.is_empty());
}

#[test]
fn the_delete_confirm_closes_once_its_chat_leaves_the_list() {
    let mut rt = switched_quick_rows();
    open_delete(&mut rt, "q0");
    assert!(present(&rt, "confirm"));
    // Another device deletes q0.
    rt.update_if(|s, _| {
        s.session.chats.list_mut().retain(|c| c.session_id != "q0");
        true
    });
    rt.update_if(|s, _| s.close_gone_chat_overlays());
    rt.frame(0.3);
    assert!(rt.state.menu_row().is_none(), "a gone chat has no row to act on");
    assert!(!present(&rt, "confirm"), "the confirm closed with its chat");
    assert!(!rt.state.overlays.is_open(DELETE_CHAT), "Back never lands on a confirm nobody sees");
}

#[test]
fn a_row_menu_closes_once_its_chat_leaves_the_list() {
    let mut rt = switched_quick_rows();
    let (x, y) = rt.find("rail-chat-q1").expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
    let items = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item"))).count();
    assert!(items(&rt) > 0, "the menu is open");
    rt.update_if(|s, _| {
        s.session.chats.list_mut().retain(|c| c.session_id != "q1");
        true
    });
    rt.update_if(|s, _| s.close_gone_chat_overlays());
    rt.frame(0.3);
    assert_eq!(items(&rt), 0, "the menu closed with its chat");
    assert!(!rt.state.overlays.is_open(CHAT_MENU), "Back never lands on a menu nobody sees");
}
