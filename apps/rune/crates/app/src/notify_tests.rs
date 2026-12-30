//! The notifications as the app reads its state: a chat's finished turn and waiting
//! permission, the chat on screen, the settings, terminal idle and exit, and clicks.

use serde_json::{Value, json};

use crate::State;
use crate::tests::{read_reply, showing_alpha};
use model::notify::terminal::{MIN_BUSY, QUIET};
use model::notify::{Notice, Target};
use model::workspace::{Event as WorkspaceEvent, Tab};

/// Alpha with its workspace on screen.
fn alpha() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    assert!(s.session.workspace.ready, "alpha's workspace shows");
    s
}

fn with_chat() -> State {
    let mut s = alpha();
    // Existing detailed-copy tests inspect project + chat titles; push_tests covers the default
    // hideContent=true privacy copy.
    s.push.hide_content = false;
    let session = json!({
        "id": "s1", "agentId": "a1", "status": "active", "title": "Deploy",
        "activeTurn": true, "openTurnId": null, "projectId": "p-a"
    });
    s.session.chat.acp.sessions.insert("s1".into(), serde_json::from_value(session).expect("a session"));
    s.notify_tick(0.0, true);
    s
}

fn end_turn(s: &mut State, seq: u64, reason: &str) {
    s.session.chat.acp.turn_end_notices.insert("s1".into(), json!({ "seq": seq, "stopReason": reason }));
    s.session.chat.acp.sessions.get_mut("s1").expect("s1").active_turn = false;
}

fn bodies(s: &State) -> Vec<&str> {
    s.notify.sent.iter().map(|n| n.body.as_str()).collect()
}

fn message(role: &str, text: &str) -> model::acp::types::ChatMessage {
    serde_json::from_value(json!({ "id": "m1", "role": role, "blocks": [{ "type": "text", "text": text }], "streaming": false, "timestamp": 0 }))
        .expect("a message")
}

fn permission(s: &mut State, id: &str) {
    let permission = json!({ "requestId": id, "agentId": "a1", "sessionId": "s1", "options": [], "toolCall": null });
    s.session.chat.acp.pending_permissions.insert(id.into(), serde_json::from_value(permission).expect("a permission"));
}

#[test]
fn a_chat_without_a_title_is_named_from_its_first_message() {
    let mut s = with_chat();
    s.session.chat.acp.sessions.get_mut("s1").expect("s1").title = None;
    s.session.chat.acp.messages.insert("s1".into(), vec![message("user", "Fix the login bug\nand the header")]);
    permission(&mut s, "r1");
    s.notify_tick(1.0, true);
    assert_eq!(bodies(&s), vec!["Fix the login bug — needs approval"], "a just-started chat names its first line");
}

#[test]
fn a_chat_title_prefers_the_live_title_then_the_index_then_the_first_message() {
    let mut s = with_chat();
    s.session.chat.acp.messages.insert("s1".into(), vec![message("user", "First words")]);
    s.session.chat.acp.session_index.push(json!({ "id": "s1", "title": "Indexed name" }).as_object().cloned().expect("an index row"));
    permission(&mut s, "r1");
    s.notify_tick(1.0, true);
    assert_eq!(bodies(&s), vec!["Deploy — needs approval"], "the live title wins");

    s.session.chat.acp.sessions.get_mut("s1").expect("s1").title = Some("  ".into());
    permission(&mut s, "r2");
    s.notify_tick(2.0, true);
    assert_eq!(bodies(&s)[1], "Indexed name — needs approval", "a blank live title falls to the index");

    s.session.chat.acp.session_index.clear();
    permission(&mut s, "r3");
    s.notify_tick(3.0, true);
    assert_eq!(bodies(&s)[2], "First words — needs approval", "with no title at all, the first message names it");
}

#[test]
fn a_chat_title_falls_back_to_the_host_list_and_then_the_placeholder() {
    let mut s = with_chat();
    s.session.chat.acp.sessions.get_mut("s1").expect("s1").title = None;
    s.session.chats.replace(vec![
        serde_json::from_value(json!({ "sessionId": "s1", "projectId": "p-a", "title": "Listed name" })).expect("a chat"),
    ]);
    permission(&mut s, "r1");
    s.notify_tick(1.0, true);
    assert_eq!(bodies(&s), vec!["Listed name — needs approval"]);

    s.session.chats.replace(Vec::new());
    permission(&mut s, "r2");
    s.notify_tick(2.0, true);
    assert_eq!(bodies(&s)[1], "Agent Chat — needs approval", "nothing names it: React's placeholder");
}

#[test]
fn a_finished_turn_pings_once_with_the_project_and_chat_names() {
    let mut s = with_chat();
    end_turn(&mut s, 1, "end_turn");
    s.notify_tick(1.0, true);
    s.notify_tick(2.0, true);
    assert_eq!(
        s.notify.sent,
        vec![Notice { title: "alpha".into(), body: "Deploy — finished".into(), target: Some(Target::Chat("s1".into())), id: None }]
    );
}

#[test]
fn a_permission_pings_unless_the_setting_is_off() {
    let mut s = with_chat();
    s.settings.settings.insert("notifyOnAgentChatNeedsYou".into(), Value::Bool(false));
    let permission = json!({ "requestId": "r1", "agentId": "a1", "sessionId": "s1", "options": [], "toolCall": null });
    s.session.chat.acp.pending_permissions.insert("r1".into(), serde_json::from_value(permission.clone()).expect("a permission"));
    s.notify_tick(1.0, true);
    assert!(s.notify.sent.is_empty());
    s.settings.settings.insert("notifyOnAgentChatNeedsYou".into(), Value::Bool(true));
    let mut second = permission;
    second["requestId"] = json!("r2");
    s.session.chat.acp.pending_permissions.insert("r2".into(), serde_json::from_value(second).expect("a permission"));
    s.notify_tick(2.0, true);
    assert_eq!(bodies(&s), vec!["Deploy — needs approval"]);
}

#[test]
fn the_chat_on_screen_pings_only_once_the_window_loses_focus() {
    let mut s = with_chat();
    s.session.workspace.step(WorkspaceEvent::AddAgentChatTab("s1".into(), None));
    end_turn(&mut s, 1, "end_turn");
    s.notify_tick(1.0, true);
    assert!(s.notify.sent.is_empty(), "the user watches it");

    s.session.chat.acp.sessions.get_mut("s1").expect("s1").active_turn = true;
    s.notify_tick(2.0, true);
    s.notify.focused = false;
    end_turn(&mut s, 2, "end_turn");
    s.notify_tick(3.0, true);
    assert_eq!(bodies(&s), vec!["Deploy — finished"]);
}

fn with_terminal() -> State {
    let mut s = alpha();
    s.session.terms.sessions.spawn(1, "p-a", None);
    let spawned = model::terminal::Spawned {
        id: "pty-1".into(),
        shell: "/bin/bash".into(),
        cwd: "/w/alpha".into(),
        pid: 7,
        cols: 80,
        rows: 24,
        claim: "c".into(),
    };
    s.session.terms.sessions.spawned(1, spawned);
    s.session.terms.names.insert("pty-1".into(), "Terminal 1".into());
    s
}

#[test]
fn a_long_terminal_burst_pings_once_it_goes_quiet() {
    let mut s = with_terminal();
    let mut at = 0.0;
    while at <= MIN_BUSY + 1.0 {
        s.notify_terminal_output("pty-1", at);
        at += 1.0;
    }
    let last = at - 1.0;
    assert_eq!(s.notify_tick(last + 1.0, true).1, Some(last + QUIET));
    assert!(s.notify.sent.is_empty());
    s.notify_tick(last + QUIET, true);
    assert_eq!(
        s.notify.sent,
        vec![Notice { title: "alpha".into(), body: "Terminal 1 — agent finished".into(), target: Some(Target::Terminal("pty-1".into())), id: None }]
    );
}

#[test]
fn a_watched_or_switched_off_terminal_stays_quiet() {
    let mut s = with_terminal();
    s.session.workspace.step(WorkspaceEvent::AddTerminalTab("pty-1".into(), None));
    s.notify_terminal_output("pty-1", 0.0);
    s.notify_terminal_output("pty-1", MIN_BUSY);
    s.notify_tick(MIN_BUSY + QUIET, true);
    assert!(s.notify.sent.is_empty(), "its tab is active in a focused window");

    s.settings.settings.insert("notifyOnTerminalIdle".into(), Value::Bool(false));
    s.notify.focused = false;
    s.notify_terminal_output("pty-1", 100.0);
    s.notify_terminal_output("pty-1", 100.0 + MIN_BUSY);
    s.notify_tick(100.0 + MIN_BUSY + QUIET, true);
    assert!(s.notify.sent.is_empty(), "the setting is off");
}

#[test]
fn an_exit_pings_done_or_failed_but_not_for_a_closed_terminal() {
    let mut s = with_terminal();
    s.notify_terminal_exit("pty-1", Some(0));
    s.notify_terminal_exit("pty-1", Some(3));
    s.notify_terminal_exit("pty-2", Some(0));
    assert_eq!(bodies(&s), vec!["Terminal 1 — DONE", "Terminal 1 — Failed (exit 3)"]);
}

#[test]
fn clicking_a_terminal_ping_selects_its_tab() {
    let mut s = with_terminal();
    s.session.workspace.step(WorkspaceEvent::AddTerminalTab("pty-1".into(), None));
    let active = |s: &State| {
        let pane = s.session.workspace.tree().active_pane_id.clone();
        let leaf = model::workspace::leaves(s.session.workspace.root()).into_iter().find(|l| l.id == pane).expect("a pane");
        leaf.tabs.iter().find(|t| Some(t.id()) == leaf.active_tab_id.as_deref()).cloned()
    };
    s.session.workspace.step(WorkspaceEvent::AddTerminalTab("pty-9".into(), None));
    assert!(matches!(active(&s), Some(Tab::Terminal { terminal_id, .. }) if terminal_id == "pty-9"));
    s.notification_clicked(&Target::Terminal("pty-1".into()).encode());
    assert!(matches!(active(&s), Some(Tab::Terminal { terminal_id, .. }) if terminal_id == "pty-1"));
    assert_eq!(s.session.terms.focused.as_deref(), Some("pty-1"));
}

#[test]
fn clicking_a_terminal_ping_comes_out_from_behind_crew() {
    let mut s = with_terminal();
    s.session.workspace.step(WorkspaceEvent::AddTerminalTab("pty-1".into(), None));
    s.crew.enter(model::crew::CrewPage::Today);
    assert!(s.in_crew());
    s.notification_clicked(&Target::Terminal("pty-1".into()).encode());
    assert!(!s.in_crew());
    assert_eq!(s.session.terms.focused.as_deref(), Some("pty-1"));
}

#[test]
fn clicking_a_chat_ping_opens_its_tab() {
    let mut s = with_chat();
    s.notify.clicks.borrow_mut().push_back(Target::Chat("s1".into()).encode());
    s.notify_tick(1.0, true);
    let open = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .any(|tab| matches!(tab, Tab::AgentChat { session_id, .. } if session_id == "s1"));
    assert!(open);
}

#[test]
fn the_snapshots_page_hides_the_chat_tab_and_a_click_returns_to_the_workspace() {
    let mut s = with_chat();
    s.session.workspace.step(WorkspaceEvent::AddAgentChatTab("s1".into(), None));
    s.route = crate::Route::Snapshots;
    end_turn(&mut s, 1, "end_turn");
    s.notify_tick(1.0, true);
    assert_eq!(bodies(&s), vec!["Deploy — finished"], "the page covers the chat's tab");

    s.notify.clicks.borrow_mut().push_back(Target::Chat("s1".into()).encode());
    let (changed, _) = s.notify_tick(2.0, true);
    assert!(changed, "the click redraws");
    assert_eq!(s.route, crate::Route::Workspace);
}

#[test]
fn clicking_a_ping_for_a_chat_the_host_list_lacks_opens_it_in_its_own_project() {
    let mut s = with_chat();
    let session = json!({
        "id": "s2", "agentId": "a1", "status": "active", "title": "Beta work",
        "activeTurn": false, "openTurnId": null, "projectId": "p-b"
    });
    s.session.chat.acp.sessions.insert("s2".into(), serde_json::from_value(session).expect("a session"));
    assert!(s.session.chats.get("s2").is_none(), "the host's chat list has not caught up");
    s.notification_clicked(&Target::Chat("s2".into()).encode());
    assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-b"), "the chat's own project shows");
    assert_eq!(s.session.chat.open_when_shown, Some(("p-b".into(), "s2".into())));
}

#[test]
fn a_terminal_click_is_dropped_when_the_user_goes_to_another_project_first() {
    let mut s = alpha();
    s.session.terms.sessions.spawn(1, "p-b", None);
    let spawned = model::terminal::Spawned {
        id: "pty-b".into(),
        shell: "/bin/bash".into(),
        cwd: "/w/beta".into(),
        pid: 8,
        cols: 80,
        rows: 24,
        claim: "c".into(),
    };
    s.session.terms.sessions.spawned(1, spawned);
    s.notification_clicked(&Target::Terminal("pty-b".into()).encode());
    assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-b"));
    assert!(s.notify.pending_terminal.is_some(), "waits for beta's workspace");
    s.select_project("p-c");
    assert!(s.notify.pending_terminal.is_none(), "the user moved on: the click is spent at once");
    s.select_project("p-b");
    s.notify_tick(1.0, true);
    assert!(s.notify.pending_terminal.is_none(), "coming back does not revive it");
}

#[test]
fn notices_posted_while_the_permission_prompt_is_open_share_it() {
    let slot = std::cell::RefCell::new(None);
    let mut asked = 0;
    let first = crate::notify::shared_request(&slot, || {
        asked += 1;
        Some(asked)
    });
    let second = crate::notify::shared_request(&slot, || {
        asked += 1;
        Some(asked)
    });
    assert_eq!((first, second, asked), (Some(1), Some(1), 1), "the browser is asked once");
    slot.borrow_mut().take();
    let third = crate::notify::shared_request(&slot, || Some(9));
    assert_eq!(third, Some(9), "an answered prompt lets the next notice ask again");
    assert_eq!(crate::notify::shared_request(&std::cell::RefCell::new(None::<u8>), || None), None);
}
