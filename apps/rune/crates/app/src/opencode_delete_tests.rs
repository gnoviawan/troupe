use client::ws::Output;
use rune::Runtime;
use troupe_protocol::ws::{WsError, WsRequestType};

use super::*;
use crate::composer_accounts_tests::{answer, calls, settle};
use crate::rail::{CHAT_MENU, DELETE_CHAT};
use crate::tests::{present, runtime_with, tap};

fn entry(id: &str, agent: &str) -> Value {
    json!({ "sessionId": id, "projectId": "p-a", "cwd": "/work", "title": "Fix the parser", "runtimeAgentId": "agent-9",
        "stableAgentNamespace": format!("config:acp-registry:{agent}"), "status": "closed", "createdAt": 1.0, "lastActivityAt": 5.0 })
}

fn change(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    settle(rt);
    rt.settle_all();
    rt.frame(rt.state.now + 0.5);
}

fn app(size: (f32, f32), chats: Value) -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = runtime_with(s, size);
    change(&mut rt, |s| s.chats_listed(Ok(Some(chats))));
    rt
}

fn desktop() -> Runtime<State> {
    app((1280.0, 800.0), json!([entry("oc", "opencode")]))
}

fn ask_delete(rt: &mut Runtime<State>, id: &str) {
    change(rt, |s| {
        let row = s.session.chats.get(id).unwrap().clone();
        s.open_chat_menu(&row, rune::PointerPress { x: 100.0, y: 100.0 }, false);
        s.open_from_menu(CHAT_MENU, DELETE_CHAT);
        (s.rail.chat, s.rail.chat_row) = (Some(id.to_owned()), Some(row));
    });
}

fn sent(rt: &Runtime<State>, kind: WsRequestType) -> Vec<Value> {
    calls(&rt.state, kind).into_iter().map(|(_, payload)| payload).collect()
}

#[test]
fn opencode_keeps_its_copy_unless_chosen() {
    let mut rt = desktop();
    ask_delete(&mut rt, "oc");
    assert!(present(&rt, KEY));
    // A choice given up does not hold for the next confirm.
    tap(&mut rt, KEY);
    tap(&mut rt, "cancel");
    ask_delete(&mut rt, "oc");
    tap(&mut rt, "confirm");
    assert!(sent(&rt, WsRequestType::DeleteAgentSession).is_empty());
    assert_eq!(sent(&rt, WsRequestType::DeleteSession), [json!({ "sessionId": "oc" })]);
}

#[test]
fn the_choice_deletes_in_opencode_first() {
    let mut rt = desktop();
    ask_delete(&mut rt, "oc");
    tap(&mut rt, KEY);
    tap(&mut rt, "confirm");
    assert_eq!(sent(&rt, WsRequestType::DeleteAgentSession), [json!({ "agentId": "agent-9", "sessionId": "oc", "stored": true })]);
    assert!(sent(&rt, WsRequestType::DeleteSession).is_empty());
    answer(&mut rt, WsRequestType::DeleteAgentSession, json!({}));
    assert_eq!(sent(&rt, WsRequestType::DeleteSession), [json!({ "sessionId": "oc" })]);
}

#[test]
fn a_failed_delete_in_opencode_is_told() {
    let mut rt = desktop();
    ask_delete(&mut rt, "oc");
    tap(&mut rt, KEY);
    tap(&mut rt, "confirm");
    let (call, _) = calls(&rt.state, WsRequestType::DeleteAgentSession).pop().unwrap();
    let error = WsError { code: "DELETE_SESSION_FAILED".into(), message: "OpenCode could not be started.".into(), details: None };
    change(&mut rt, |s| {
        s.apply(Output::Reply { call, result: Err(error) });
    });
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Could not delete this chat in OpenCode"));
    assert_eq!(sent(&rt, WsRequestType::DeleteSession).len(), 1);
}

#[test]
fn other_agents_and_running_chats_offer_no_choice() {
    let mut rt = app((1280.0, 800.0), json!([entry("cc", "claude-acp"), entry("oc", "opencode")]));
    ask_delete(&mut rt, "cc");
    assert!(present(&rt, "confirm") && !present(&rt, KEY));
    change(&mut rt, |s| {
        s.close(DELETE_CHAT);
        s.install_new_chat("oc", "agent-1");
    });
    ask_delete(&mut rt, "oc");
    assert!(present(&rt, "confirm") && !present(&rt, KEY));
}

#[test]
fn an_earlier_opencode_part_of_a_chat_counts() {
    let mut later = entry("cc", "claude-acp");
    later["continuedFrom"] = json!("oc");
    later["createdAt"] = json!(2.0);
    let mut rt = app((1280.0, 800.0), json!([later, entry("oc", "opencode")]));
    ask_delete(&mut rt, "cc");
    tap(&mut rt, KEY);
    tap(&mut rt, "confirm");
    let sent = sent(&rt, WsRequestType::DeleteAgentSession);
    assert!(sent.contains(&json!({ "agentId": "agent-9", "sessionId": "oc", "stored": true })), "{sent:?}");
    assert!(sent.contains(&json!({ "agentId": "agent-9", "sessionId": "cc" })), "{sent:?}");
}

/// Not a check: renders the confirm and the notice of a continued chat to `opencode-*.png`.
/// `cargo test -p troupe-app opencode_sessions_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_sessions_png() {
    fn save(rt: &mut Runtime<State>, name: &str) {
        change(rt, |_| {});
        let px = rt.capture_subtree_pixels("troupe-root").unwrap_or_else(|e| panic!("{e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("opencode-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    for (size, name) in [((1280.0, 800.0), "delete"), ((390.0, 844.0), "delete-phone")] {
        let mut rt = app(size, json!([entry("oc", "opencode")]));
        ask_delete(&mut rt, "oc");
        tap(&mut rt, KEY);
        save(&mut rt, name);
    }
    let mut rt = desktop();
    change(&mut rt, |s| {
        s.session.host = Some(crate::host::Host::quiet());
        s.install_new_chat("oc", "agent-1");
        s.session.chat.loaded.insert("oc".into());
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("oc".into(), None));
    });
    let ask = crate::chat_docks_tests::ask;
    ask(&mut rt, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "oc", "turnId": "t1", "content": [{ "type": "text", "text": "Fix the parser" }] }, 2] }));
    ask(&mut rt, json!({ "_onMessageChunk": [{ "sessionId": "oc", "role": "agent", "content": { "type": "text", "text": "The parser now accepts empty lines." } }] }));
    ask(&mut rt, json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "oc", "turnId": "t1", "stopReason": "end_turn" }, 4] }));
    let detail = "OpenCode no longer had this conversation. The next message carries this summary.\n\nUser: Fix the parser\nAgent: The parser now accepts empty lines.";
    ask(&mut rt, json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "oc", "toolCall": { "toolCallId": "troupe-trace:info:handoff-1", "kind": "other", "status": "completed",
        "title": "Continued in a new OpenCode session", "content": [{ "type": "content", "content": { "type": "text", "text": detail } }] } }, 5] }));
    let toggle = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with("-toggle") && k.contains("handoff")).or_else(|| {
        rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Continued in a new OpenCode session")).and_then(|e| e.key)
    });
    crate::tests::tap_settled(&mut rt, &toggle.expect("the divider"));
    save(&mut rt, "continued");
}
