use client::ws::Output;
use model::chat_route::Write;
use model::workspace::{Event as WorkspaceEvent, Tab};
use rune::Runtime;
use serde_json::json;

use crate::new_chat::QuickView;
use crate::{Route, State};

fn shell() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 7, result: Ok(None) });
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// One handler and the poll's route steps: the tick, then the workspace effects drained.
fn set(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    let mut f = Some(f);
    rt.update_if(|s, _| {
        if let Some(f) = f.take() {
            f(s);
        }
        s.chat_route_tick();
        s.sync_chats();
        s.persist_workspace();
        true
    });
    let now = rt.state.now;
    rt.frame(now + 0.1);
}

fn push(hash: &str) -> Write {
    Write::Push(hash.into())
}

fn chat_tab(s: &mut State, session: &str) {
    s.install_chat(session, json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a" }));
    s.workspace.step(WorkspaceEvent::AddAgentChatTab(session.into(), None));
}

fn select(s: &mut State, wanted: impl Fn(&Tab) -> bool) {
    let leaf = model::workspace::leaves(s.workspace.root())[0].clone();
    let tab = leaf.tabs.iter().find(|t| wanted(t)).expect("the tab").id().to_owned();
    s.workspace.step(WorkspaceEvent::SetActiveTab(leaf.id.clone(), tab));
}

fn is_chat(session: &'static str) -> impl Fn(&Tab) -> bool {
    move |t| matches!(t, Tab::AgentChat { session_id, .. } if session_id == session)
}

fn active_chat(s: &State) -> Option<String> {
    let leaf = model::workspace::leaves(s.workspace.root())[0].clone();
    leaf.tabs.iter().find(|t| Some(t.id()) == leaf.active_tab_id.as_deref()).and_then(|t| match t {
        Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
        _ => None,
    })
}

#[test]
fn a_chat_route_shows_the_workspace_not_page_not_found() {
    assert_eq!(Route::from_hash("#/c/chat-1"), Route::Workspace);
    assert_eq!(Route::from_hash("#/c/chat-1?x=1"), Route::Workspace);
    assert_eq!(Route::from_hash("#/nope"), Route::NotFound("/nope".into()));
}

#[test]
fn a_chat_tab_added_or_activated_puts_its_route_on_the_url() {
    let mut rt = shell();
    set(&mut rt, |s| chat_tab(s, "chat-1"));
    assert_eq!(rt.state.chat_route.writes, [push("#/c/chat-1")]);
    set(&mut rt, |s| chat_tab(s, "chat-2"));
    assert_eq!(rt.state.chat_route.writes, [push("#/c/chat-1"), push("#/c/chat-2")]);
    set(&mut rt, |s| select(s, is_chat("chat-2")));
    assert_eq!(rt.state.chat_route.writes.len(), 2, "the URL already names it");
    set(&mut rt, |s| select(s, is_chat("chat-1")));
    assert_eq!(rt.state.chat_route.writes.last(), Some(&push("#/c/chat-1")));
}

#[test]
fn a_remapped_chat_replaces_its_entry() {
    let mut rt = shell();
    set(&mut rt, |s| chat_tab(s, "chat-1"));
    set(&mut rt, |s| s.chat_route_navigate("chat-9", Some("chat-1")));
    assert_eq!(rt.state.chat_route.writes.last(), Some(&Write::Replace("#/c/chat-9".into())));
}

#[test]
fn a_launch_on_a_chat_route_opens_that_chat_once_the_lists_are_in() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.chats.is_loaded = false;
        s.chat_route_start("#/c/chat-9");
    });
    assert_eq!(active_chat(&rt.state), None, "waits for the chat list");
    set(&mut rt, |s| s.chats_listed(Ok(None)));
    assert_eq!(active_chat(&rt.state).as_deref(), Some("chat-9"));
    assert!(rt.state.chat_route.writes.is_empty(), "the routed chat writes no new entry");
}

#[test]
fn a_routed_quick_chat_opens_in_the_quick_view_without_a_workspace() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.chats.is_loaded = false;
        s.workspace.ready = false;
        s.chat_route_start("#/c/q1");
    });
    let row = json!([{ "sessionId": "q1", "agentId": "a", "projectId": "__unassigned__", "kind": "quick", "title": "Q", "createdAt": 1, "updatedAt": 1 }]);
    set(&mut rt, |s| s.chats_listed(Ok(Some(row.clone()))));
    assert_eq!(rt.state.new_chat.quick, Some(QuickView::Chat("q1".into())));
    assert!(rt.state.chat_route.writes.is_empty());
}

#[test]
fn back_and_forward_open_the_chat_the_url_names() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.chats_listed(Ok(None));
        chat_tab(s, "chat-1");
        chat_tab(s, "chat-2");
    });
    let writes = rt.state.chat_route.writes.len();
    set(&mut rt, |s| s.chat_route.incoming.borrow_mut().push_back("#/c/chat-1".into()));
    assert_eq!(active_chat(&rt.state).as_deref(), Some("chat-1"));
    assert_eq!(rt.state.chat_route.writes.len(), writes, "a history move writes no entry");
    set(&mut rt, |s| s.chat_route.incoming.borrow_mut().push_back("#/snapshots".into()));
    assert_eq!(rt.state.route, Route::Snapshots);
}

#[test]
fn back_to_the_root_closes_the_quick_chat() {
    let mut rt = shell();
    set(&mut rt, |s| s.new_chat.quick = Some(QuickView::Chat("q1".into())));
    assert_eq!(rt.state.chat_route.writes, [push("#/c/q1")], "the quick chat puts its route on the URL");
    set(&mut rt, |s| s.chat_route.incoming.borrow_mut().push_back("#/".into()));
    assert_eq!(rt.state.new_chat.quick, None);
    assert_eq!(rt.state.chat_route.writes.len(), 1, "no entry for the move itself");
}

#[test]
fn a_project_switch_leaves_the_chat_route_and_cancels_a_waiting_one() {
    let mut rt = shell();
    set(&mut rt, |s| chat_tab(s, "chat-1"));
    set(&mut rt, |s| s.select_project("p-b"));
    assert_eq!(rt.state.chat_route.writes.last(), Some(&push("#/")));
    set(&mut rt, |s| {
        s.chats.is_loaded = false;
        s.chat_route_start("#/c/chat-7");
        s.select_project("p-a");
    });
    assert_eq!(rt.state.chat_route.pending, None, "the user picked a project first");
}

#[test]
fn a_history_move_to_a_chat_of_another_project_writes_no_entry() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.chats_listed(Ok(None));
        chat_tab(s, "chat-1");
        s.install_chat("chat-b", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-b" }));
    });
    let writes = rt.state.chat_route.writes.len();
    set(&mut rt, |s| s.chat_route.incoming.borrow_mut().push_back("#/c/chat-b".into()));
    assert_eq!(rt.state.projects.store.active_project_id, "p-b", "the chat opens in its own project");
    assert_eq!(rt.state.chat_route.writes.len(), writes, "the switch writes no #/ entry");
    set(&mut rt, |s| s.select_project("p-a"));
    assert_eq!(rt.state.chat_route.writes.last(), Some(&push("#/")), "a later explicit switch still clears");
}

/// `set` with the web hash router on: it reads and writes the URL before and after the step,
/// as the frames around it do.
fn routed(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    set(rt, |s| {
        s.first_run.gate = crate::first_run::Gate::Ok;
        s.follow_hash();
        f(s);
        s.follow_hash();
    });
    rt.update_if(|s, _| {
        s.follow_hash();
        true
    });
}

#[test]
fn opening_a_chat_over_snapshots_leaves_snapshots_and_puts_its_route_on_the_url() {
    let mut rt = shell();
    routed(&mut rt, |s| {
        s.chats_listed(Ok(None));
        chat_tab(s, "chat-1");
    });
    assert_eq!(rt.state.url_hash(), "#/c/chat-1");
    routed(&mut rt, crate::State::open_snapshots);
    assert_eq!((rt.state.route.clone(), rt.state.url_hash()), (Route::Snapshots, "#/snapshots".into()));
    routed(&mut rt, |s| s.open_chat("chat-1"));
    assert_eq!(rt.state.route, Route::Workspace, "the chat leaves Snapshots");
    assert_eq!(rt.state.chat_route.writes.last(), Some(&push("#/c/chat-1")), "a new entry, as React's navigate pushes");
    routed(&mut rt, |_| {});
    assert_eq!(rt.state.url_hash(), "#/c/chat-1", "the next poll keeps the chat's route");
}

#[test]
fn back_and_forward_after_a_snapshots_round_trip_follow_the_url() {
    let mut rt = shell();
    routed(&mut rt, |s| {
        s.chats_listed(Ok(None));
        chat_tab(s, "chat-1");
        chat_tab(s, "chat-2");
    });
    routed(&mut rt, crate::State::open_snapshots);
    routed(&mut rt, |s| s.open_chat("chat-1"));
    let writes = &rt.state.chat_route.writes;
    assert!(
        writes.ends_with(&[Write::Replace("#/snapshots".into()), push("#/c/chat-1")]),
        "Snapshots holds its own entry and the chat pushes a new one for Forward: {writes:?}"
    );
    assert_eq!(rt.state.url_hash(), "#/c/chat-1");
    // Back lands on the Snapshots entry, Forward on the chat's.
    routed(&mut rt, |s| s.chat_route.incoming.borrow_mut().push_back("#/snapshots".into()));
    assert_eq!((rt.state.route.clone(), rt.state.url_hash()), (Route::Snapshots, "#/snapshots".into()));
    routed(&mut rt, |s| select(s, is_chat("chat-2")));
    routed(&mut rt, |s| s.chat_route.incoming.borrow_mut().push_back("#/c/chat-1".into()));
    assert_eq!(rt.state.route, Route::Workspace);
    assert_eq!(active_chat(&rt.state).as_deref(), Some("chat-1"));
    assert_eq!(rt.state.url_hash(), "#/c/chat-1");
}

#[test]
fn after_snapshots_left_for_the_root_a_click_on_the_chat_puts_its_route_back() {
    let mut rt = shell();
    routed(&mut rt, |s| {
        s.chats_listed(Ok(None));
        chat_tab(s, "chat-1");
    });
    routed(&mut rt, crate::State::open_snapshots);
    routed(&mut rt, |s| s.route = Route::Workspace);
    assert_eq!(rt.state.url_hash(), "#/", "the hash router took the URL to the root");
    // The URL no longer names chat-1, so a reload would lose it: a click on it names it again.
    routed(&mut rt, |s| s.open_chat("chat-1"));
    assert_eq!(rt.state.chat_route.writes.last(), Some(&push("#/c/chat-1")));
    assert_eq!(rt.state.url_hash(), "#/c/chat-1");
}
