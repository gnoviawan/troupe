use client::ws::Output;
use model::chat_route::Write;
use model::workspace::{Event as WorkspaceEvent, Tab};
use rune::Runtime;
use serde_json::json;

use crate::chat_route::Arrival;
use crate::first_run::Gate;
use crate::new_chat::QuickView;
use crate::{Route, State};

fn shell() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(Output::Reply {
        call: 8,
        result: Ok(None),
    });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// One handler, then the app's real poll (`crate::poll`), as a frame runs them.
fn set(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    let now = rt.state.now + 0.1;
    let mut f = Some(f);
    rt.update_if(|s, tx| {
        if let Some(f) = f.take() {
            f(s);
        }
        crate::poll(s, now, tx);
        true
    });
    rt.frame(now);
}

/// A browser move the user made.
fn moved(s: &mut State, hash: &str) {
    s.chat_route
        .incoming
        .borrow_mut()
        .push_back(Arrival::user(hash));
}

fn push(hash: &str) -> Write {
    Write::Push(hash.into())
}

fn chat_tab(s: &mut State, session: &str) {
    s.install_chat(
        session,
        json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a" }),
    );
    s.workspace
        .step(WorkspaceEvent::AddAgentChatTab(session.into(), None));
}

fn select(s: &mut State, wanted: impl Fn(&Tab) -> bool) {
    let leaf = model::workspace::leaves(s.workspace.root())[0].clone();
    let tab = leaf
        .tabs
        .iter()
        .find(|t| wanted(t))
        .expect("the tab")
        .id()
        .to_owned();
    s.workspace
        .step(WorkspaceEvent::SetActiveTab(leaf.id.clone(), tab));
}

fn is_chat(session: &'static str) -> impl Fn(&Tab) -> bool {
    move |t| matches!(t, Tab::AgentChat { session_id, .. } if session_id == session)
}

fn active_chat(s: &State) -> Option<String> {
    let leaf = model::workspace::leaves(s.workspace.root())[0].clone();
    leaf.tabs
        .iter()
        .find(|t| Some(t.id()) == leaf.active_tab_id.as_deref())
        .and_then(|t| match t {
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
    assert_eq!(
        rt.state.chat_route.writes,
        [push("#/c/chat-1"), push("#/c/chat-2")]
    );
    set(&mut rt, |s| select(s, is_chat("chat-2")));
    assert_eq!(
        rt.state.chat_route.writes.len(),
        2,
        "the URL already names it"
    );
    set(&mut rt, |s| select(s, is_chat("chat-1")));
    assert_eq!(rt.state.chat_route.writes.last(), Some(&push("#/c/chat-1")));
}

#[test]
fn a_remapped_chat_replaces_its_entry() {
    let mut rt = shell();
    set(&mut rt, |s| chat_tab(s, "chat-1"));
    set(&mut rt, |s| s.chat_route_navigate("chat-9", Some("chat-1")));
    assert_eq!(
        rt.state.chat_route.writes.last(),
        Some(&Write::Replace("#/c/chat-9".into()))
    );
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
    assert!(
        rt.state.chat_route.writes.is_empty(),
        "the routed chat writes no new entry"
    );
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
    set(&mut rt, |s| moved(s, "#/c/chat-1"));
    assert_eq!(active_chat(&rt.state).as_deref(), Some("chat-1"));
    assert_eq!(
        rt.state.chat_route.writes.len(),
        writes,
        "a history move writes no entry"
    );
    set(&mut rt, |s| moved(s, "#/snapshots"));
    assert_eq!(rt.state.route, Route::Snapshots);
}

#[test]
fn back_to_the_root_closes_the_quick_chat() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.new_chat.quick = Some(QuickView::Chat("q1".into()))
    });
    assert_eq!(
        rt.state.chat_route.writes,
        [push("#/c/q1")],
        "the quick chat puts its route on the URL"
    );
    set(&mut rt, |s| moved(s, "#/"));
    assert_eq!(rt.state.new_chat.quick, None);
    assert_eq!(
        rt.state.chat_route.writes.len(),
        1,
        "no entry for the move itself"
    );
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
    assert_eq!(
        rt.state.chat_route.pending, None,
        "the user picked a project first"
    );
}

#[test]
fn a_history_move_to_a_chat_of_another_project_writes_no_entry() {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.chats_listed(Ok(None));
        chat_tab(s, "chat-1");
        s.install_chat(
            "chat-b",
            json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-b" }),
        );
    });
    let writes = rt.state.chat_route.writes.len();
    set(&mut rt, |s| moved(s, "#/c/chat-b"));
    assert_eq!(
        rt.state.projects.store.active_project_id, "p-b",
        "the chat opens in its own project"
    );
    assert_eq!(
        rt.state.chat_route.writes.len(),
        writes,
        "the switch writes no #/ entry"
    );
    set(&mut rt, |s| s.select_project("p-a"));
    assert_eq!(
        rt.state.chat_route.writes.last(),
        Some(&push("#/")),
        "a later explicit switch still clears"
    );
}

/// A shell on the web (`Gate::Ok`, the first-run gate passed) or native (`Gate::Off`), with
/// chat-1 and chat-2 open and chat-1's route on the URL.
fn routed_shell(gate: Gate) -> Runtime<State> {
    let mut rt = shell();
    set(&mut rt, |s| {
        s.first_run.gate = gate;
        s.chats_listed(Ok(None));
        chat_tab(s, "chat-2");
        chat_tab(s, "chat-1");
    });
    assert_eq!(rt.state.url_hash(), "#/c/chat-1");
    rt
}

const GATES: [Gate; 2] = [Gate::Off, Gate::Ok];

/// The overlay closes: its sentinels go, and the overlay history's own back step lands on the
/// entry under them, still at `stale`.
fn overlay_closed(s: &mut State, stale: &str) {
    s.chat_route.sentinel = false;
    s.chat_route.incoming.borrow_mut().push_back(Arrival {
        hash: stale.into(),
        overlay_back: true,
    });
}

// Failure 1: the router's own chat write must never read back as user navigation.
#[test]
fn snapshots_opened_over_a_routed_chat_stays_open() {
    for gate in GATES {
        let mut rt = routed_shell(gate);
        set(&mut rt, State::open_snapshots);
        set(&mut rt, |_| {});
        set(&mut rt, |_| {});
        assert_eq!(rt.state.route, Route::Snapshots, "{gate:?}");
        assert_eq!(rt.state.url_hash(), "#/snapshots", "{gate:?}");
    }
}

// Failure 1 with the mobile drawer open, and failure 2's second half: Snapshots picked in the
// drawer while a chat is on screen.
#[test]
fn snapshots_picked_in_the_drawer_over_a_chat_does_not_bounce_back_to_the_chat() {
    for gate in GATES {
        let mut rt = routed_shell(gate);
        set(&mut rt, |s| {
            s.open_drawer();
            s.chat_route.sentinel = true;
        });
        set(&mut rt, State::open_snapshots);
        assert_eq!(
            rt.state.url_hash(),
            "#/c/chat-1",
            "{gate:?}: the write waits for the drawer's entry to go"
        );
        set(&mut rt, |s| overlay_closed(s, "#/c/chat-1"));
        set(&mut rt, |_| {});
        assert_eq!(
            rt.state.route,
            Route::Snapshots,
            "{gate:?}: the stale entry is not followed"
        );
        assert_eq!(rt.state.url_hash(), "#/snapshots", "{gate:?}");
        assert_eq!(
            rt.state.chat_route.writes.last(),
            Some(&push("#/snapshots")),
            "{gate:?}"
        );
    }
}

// Failure 2: a palette pick that leaves Snapshots for a chat.
#[test]
fn a_palette_pick_that_leaves_snapshots_for_a_chat_holds_and_pushes_the_chat() {
    for gate in GATES {
        let mut rt = routed_shell(gate);
        set(&mut rt, State::open_snapshots);
        set(&mut rt, |s| s.chat_route.sentinel = true);
        set(&mut rt, |s| s.open_chat("chat-2"));
        assert_eq!(rt.state.route, Route::Workspace, "{gate:?}");
        set(&mut rt, |s| overlay_closed(s, "#/snapshots"));
        set(&mut rt, |_| {});
        assert_eq!(
            rt.state.route,
            Route::Workspace,
            "{gate:?}: no bounce back to Snapshots"
        );
        assert_eq!(
            active_chat(&rt.state).as_deref(),
            Some("chat-2"),
            "{gate:?}"
        );
        assert_eq!(rt.state.url_hash(), "#/c/chat-2", "{gate:?}");
        assert_eq!(
            rt.state.chat_route.writes.last(),
            Some(&push("#/c/chat-2")),
            "{gate:?}: the queued chat push went out"
        );
    }
}

// Failure 2: the restore confirm closes as the restore returns to the workspace.
#[test]
fn a_restore_confirm_closing_onto_the_snapshots_entry_keeps_the_workspace() {
    for gate in GATES {
        let mut rt = routed_shell(gate);
        set(&mut rt, State::open_snapshots);
        set(&mut rt, |s| s.chat_route.sentinel = true);
        set(&mut rt, |s| s.route = Route::Workspace);
        set(&mut rt, |s| overlay_closed(s, "#/snapshots"));
        set(&mut rt, |_| {});
        assert_eq!(rt.state.route, Route::Workspace, "{gate:?}");
        assert_eq!(rt.state.url_hash(), "#/", "{gate:?}");
    }
}

// Failure 3: Snapshots is a new entry, so Back from it lands on the chat.
#[test]
fn snapshots_pushes_so_back_returns_to_the_chat() {
    for gate in GATES {
        let mut rt = routed_shell(gate);
        set(&mut rt, State::open_snapshots);
        let writes = &rt.state.chat_route.writes;
        assert!(
            writes.ends_with(&[push("#/c/chat-1"), push("#/snapshots")]),
            "{gate:?}: {writes:?}"
        );
        let count = writes.len();
        set(&mut rt, |s| moved(s, "#/c/chat-1"));
        assert_eq!(rt.state.route, Route::Workspace, "{gate:?}");
        assert_eq!(
            active_chat(&rt.state).as_deref(),
            Some("chat-1"),
            "{gate:?}"
        );
        assert_eq!(
            rt.state.chat_route.writes.len(),
            count,
            "{gate:?}: Back writes nothing"
        );
    }
}

// Failure 4: re-opening the chat already active leaves Snapshots, with or without a URL write.
#[test]
fn reopening_the_active_chat_from_snapshots_leaves_snapshots() {
    for gate in GATES {
        let mut rt = routed_shell(gate);
        set(&mut rt, State::open_snapshots);
        set(&mut rt, |s| s.open_chat("chat-1"));
        assert_eq!(rt.state.route, Route::Workspace, "{gate:?}");
        assert_eq!(rt.state.url_hash(), "#/c/chat-1", "{gate:?}");
        // The URL already names the chat when its open comes: no write, and Snapshots still goes.
        let count = rt.state.chat_route.writes.len();
        set(&mut rt, |s| {
            s.route = Route::Snapshots;
            s.chat_route_navigate("chat-1", None);
        });
        assert_eq!(
            rt.state.route,
            Route::Workspace,
            "{gate:?}: no write, still left"
        );
        assert_eq!(rt.state.chat_route.writes.len(), count, "{gate:?}");
    }
}

#[test]
fn back_and_forward_after_a_snapshots_round_trip_follow_the_url() {
    for gate in GATES {
        let mut rt = routed_shell(gate);
        set(&mut rt, State::open_snapshots);
        set(&mut rt, |s| s.open_chat("chat-2"));
        let writes = &rt.state.chat_route.writes;
        assert!(
            writes.ends_with(&[push("#/snapshots"), push("#/c/chat-2")]),
            "{gate:?}: {writes:?}"
        );
        set(&mut rt, |s| moved(s, "#/snapshots"));
        assert_eq!(
            (rt.state.route.clone(), rt.state.url_hash()),
            (Route::Snapshots, "#/snapshots".into()),
            "{gate:?}"
        );
        set(&mut rt, |s| moved(s, "#/c/chat-2"));
        assert_eq!(rt.state.route, Route::Workspace, "{gate:?}");
        assert_eq!(
            active_chat(&rt.state).as_deref(),
            Some("chat-2"),
            "{gate:?}"
        );
        assert_eq!(rt.state.url_hash(), "#/c/chat-2", "{gate:?}");
    }
}

#[test]
fn after_snapshots_left_for_the_root_a_click_on_the_chat_puts_its_route_back() {
    let mut rt = routed_shell(Gate::Ok);
    set(&mut rt, State::open_snapshots);
    set(&mut rt, |s| s.route = Route::Workspace);
    assert_eq!(
        rt.state.chat_route.writes.last(),
        Some(&push("#/")),
        "leaving Snapshots pushes the root"
    );
    set(&mut rt, |s| s.open_chat("chat-1"));
    assert_eq!(rt.state.chat_route.writes.last(), Some(&push("#/c/chat-1")));
}

#[test]
fn a_token_landing_comes_off_the_url_and_is_never_the_routes_hash() {
    let mut rt = shell();
    set(&mut rt, |s| s.chat_route_start("#token=a%2Bb"));
    assert_eq!(rt.state.chat_route.landing_token.as_deref(), Some("a+b"));
    assert_eq!(
        rt.state.chat_route.hash, "",
        "the token never sits in the route's hash"
    );
    assert_eq!(rt.state.route, Route::Workspace, "not a 404 for the token");
    assert_eq!(
        rt.state.chat_route.writes.first(),
        Some(&Write::Replace(String::new()))
    );
}

#[test]
fn a_token_landing_mid_session_is_taken_and_the_route_put_back() {
    let mut rt = routed_shell(Gate::Ok);
    set(&mut rt, |s| moved(s, "#token=tok"));
    assert_eq!(
        rt.state.chat_route.writes.last(),
        Some(&Write::Replace("#/c/chat-1".into()))
    );
    assert_eq!(rt.state.url_hash(), "#/c/chat-1");
    assert_eq!(rt.state.route, Route::Workspace);
}
