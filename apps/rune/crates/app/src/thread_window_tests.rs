use client::ws::Output;
use rune::Runtime;
use serde_json::json;

use super::*;
use crate::Route;
use crate::tests::{connected, present, projects_frame, read_reply, runtime_with, tap};

fn listed(session: &str, title: &str, project: &str) -> Output {
    Output::Reply {
        call: 6,
        result: Ok(Some(json!([{
            "sessionId": session,
            "projectId": project,
            "title": title,
            "lastActivityAt": 1.0
        }]))),
    }
}

fn booted() -> State {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, serde_json::Value::Null));
    }
    s.apply(projects_frame());
    s
}

fn show(s: State) -> Runtime<State> {
    force_supported(true);
    CLOSED.with(|cell| cell.set(false));
    let _ = take_opens();
    runtime_with(s, (1280.0, 800.0))
}

#[test]
fn a_missing_chat_says_so_and_closes_the_window() {
    let mut s = booted();
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([]))),
    });
    s.route = Route::ThreadWindow("gone".into());
    let mut rt = show(s);
    assert!(!present(&rt, "shell-rail") && !present(&rt, "project-item-p-a"));
    assert!(present(&rt, "thread-window-missing"));
    tap(&mut rt, "thread-window-close");
    assert!(closed_for_test());
}

#[test]
fn a_failed_list_offers_another_read_and_does_not_say_the_chat_is_gone() {
    let mut s = booted();
    s.session.chats_list_error = true;
    s.route = Route::ThreadWindow("s1".into());
    let rt = show(s);
    assert!(present(&rt, "thread-window-load-error"));
    assert!(!present(&rt, "thread-window-missing"));
}

#[test]
fn a_listed_chat_shows_its_project_and_title() {
    let mut s = booted();
    s.apply(listed("s1", "Fix login", "p-a"));
    s.route = Route::ThreadWindow("s1".into());
    let rt = show(s);
    assert!(!present(&rt, "thread-window-missing"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("thread-window-project")
                && e.text.as_deref() == Some("alpha"))
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("thread-window-title")
                && e.text.as_deref() == Some("Fix login"))
    );
}

#[test]
fn the_row_button_opens_a_named_window_and_a_block_offers_a_tab() {
    let mut s = booted();
    s.apply(listed("chat-0", "Chat 0", "p-a"));
    let mut rt = show(s);
    assert!(present(&rt, "rail-chat-popout-chat-0"));
    // The pointer on the row lights its hover group, which shows the pop-out.
    let (x, y) = rt.find("rail-chat-popout-chat-0").expect("the pop-out");
    rt.pointer_move(x, y);
    rt.frame(0.016);
    tap(&mut rt, "rail-chat-popout-chat-0");
    let opened = take_opens();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].name, "troupe-chat-chat-0");
    assert!(opened[0].features.starts_with("popup=yes,"));
    assert_eq!(
        rt.state.route,
        Route::Workspace,
        "the opener keeps its own window"
    );

    fail_next_open();
    tap(&mut rt, "rail-chat-popout-chat-0");
    assert_eq!(rt.state.popout_blocked.len(), 1);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("Open in new tab"))
    );
}

#[test]
fn the_hash_is_a_thread_window_and_a_chat_route_is_not() {
    assert_eq!(
        Route::from_hash("#/popout/c/s1"),
        Route::ThreadWindow("s1".into())
    );
    assert_eq!(
        Route::from_hash("#/popout/c/a%2Fb"),
        Route::ThreadWindow("a/b".into())
    );
    assert_eq!(Route::from_hash("#/c/s1"), Route::Workspace);
    assert!(matches!(
        Route::from_hash("#/popout/c/"),
        Route::NotFound(_)
    ));
}

#[test]
fn each_blocked_pop_out_keeps_its_own_tab_fallback() {
    let mut s = booted();
    force_supported(true);
    let _ = take_opens();
    fail_next_open();
    s.pop_out_chat("chat-a");
    fail_next_open();
    s.pop_out_chat("chat-b");
    let toasts: Vec<u64> = s.popout_blocked.keys().copied().collect();
    assert_eq!(toasts.len(), 2, "two blocked chats keep two fallbacks");
    s.popout_toast_action(toasts[0]);
    let opened = take_opens();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].session_id, "chat-a");
    assert!(opened[0].tab);
    assert_eq!(s.popout_blocked.values().collect::<Vec<_>>(), ["chat-b"]);
}

#[test]
fn a_thread_window_does_not_move_the_openers_active_pane() {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    let chat_pane = rt.state.session.workspace.tree().active_pane_id.clone();
    rt.update_if(|s, _| {
        let first = s.session.workspace.tree().active_pane_id.clone();
        let tab = model::workspace::Tab::AgentChat { id: "chat-other".into(), session_id: "other".into(), mount_key: None };
        s.session.workspace.step(model::workspace::Event::SplitPane(first, model::workspace::Direction::Horizontal, tab, None, None));
        true
    });
    let active = rt.state.session.workspace.tree().active_pane_id.clone();
    assert_ne!(active, chat_pane, "the split's pane is the active one");
    // The popout's own route: its workspace is the opener's layout, which must not move.
    rt.update_if(|s, _| {
        s.route = Route::ThreadWindow("chat-1".into());
        s.focus_chat_pane("chat-1");
        true
    });
    assert_eq!(rt.state.session.workspace.tree().active_pane_id, active, "SetActivePane is not sent on a stale layout");
}

#[test]
fn a_chat_already_in_the_active_pane_does_not_move_the_workspace() {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    let active = rt.state.session.workspace.tree().active_pane_id.clone();
    rt.update_if(|s, _| {
        s.focus_chat_pane("chat-1");
        true
    });
    assert_eq!(rt.state.session.workspace.tree().active_pane_id, active, "it is already the pane the chat shows in");
}

#[test]
fn a_right_click_on_the_composer_opens_the_text_field_menu() {
    let mut s = booted();
    s.apply(listed("s1", "Fix login", "p-a"));
    s.route = Route::ThreadWindow("s1".into());
    // The transcript is in, so the draft takes typing.
    s.session.chat.loaded.insert("s1".into());
    s.session.host = Some(crate::host::Host::quiet());
    let mut rt = show(s);
    let field = rt
        .elements()
        .iter()
        .filter_map(|e| e.key.clone())
        .find(|k| k.ends_with("-field"))
        .expect("the thread's composer field");
    let (x, y) = rt.find(&field).expect("drawn");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.1);
    rt.frame(0.2);
    let menu = format!("{}-menu", ui::overlay::text_menu::MENU);
    assert!(present(&rt, &menu), "the thread window draws the menu");
    ui::overlay::text_menu::close();
}

#[test]
fn enter_adds_no_line_in_a_native_thread_window_of_the_default_size() {
    let mut s = booted();
    s.apply(listed("s1", "Fix login", "p-a"));
    s.route = Route::ThreadWindow("s1".into());
    s.session.chat.loaded.insert("s1".into());
    s.session.host = Some(crate::host::Host::quiet());
    let mut rt = runtime_with(s, (720.0, 860.0));
    let field = rt.elements().iter().filter_map(|e| e.key.clone()).find(|k| k.ends_with("-field")).expect("the field");
    tap(&mut rt, &field);
    rt.key(rune::KeyEvent { key: rune::Key::Text("h".into()), mods: rune::Mods::default() });
    rt.frame(0.1);
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
    rt.frame(0.2);
    let host = crate::composer::Host::Chat("s1".into());
    let text = rt.state.draft(&host).map(|d| d.edit.text.clone()).unwrap_or_default();
    // The phone layout, which this width takes in a browser, would add a line. This chat has no
    // agent to send to, so the draft stays.
    assert_eq!(text, "h");
}
