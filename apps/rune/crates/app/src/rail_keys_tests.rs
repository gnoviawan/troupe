//! Keyboard navigation of the rail's rows (`RailProjectChats.test.tsx` and
//! `ProjectSidebar.test.tsx` cover React).

use client::ws::Output;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::tests::{chats_state, connected, present, projects_frame, read_reply, runtime_with, shared_layout_state};

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn focus(rt: &mut Runtime<State>, key: &str) {
    let key = key.to_owned();
    rt.update(move |_, tx| tx.focus_when_shown(&key, false));
    rt.frame(0.016);
    rt.frame(0.032);
}

#[test]
fn up_and_down_move_between_rows_and_left_goes_to_the_project() {
    let mut rt = runtime_with(shared_layout_state(3), (1280.0, 800.0));
    focus(&mut rt, "rail-chat-chat-0");
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-0"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-1"));
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-0"));
    press(&mut rt, Key::Left);
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-a"));
    // Left on the project folds its chats, Right unfolds them.
    press(&mut rt, Key::Left);
    assert!(!present(&rt, "rail-chat-chat-0"));
    press(&mut rt, Key::Right);
    assert!(present(&rt, "rail-chat-chat-0"));
}

#[test]
fn p_pins_and_e_archives_the_focused_chat() {
    let mut rt = runtime_with(shared_layout_state(3), (1280.0, 800.0));
    focus(&mut rt, "rail-chat-chat-2");
    press(&mut rt, Key::Text("p".into()));
    assert!(rt.state.chat_arrange("p-a", "chat-2").expect("arrange").pinned);
    focus(&mut rt, "rail-chat-chat-1");
    press(&mut rt, Key::Text("e".into()));
    assert!(rt.state.chat_arrange("p-a", "chat-1").expect("arrange").archived);
}

#[test]
fn up_and_down_pass_over_show_more() {
    // Six chats: the fifth row is the last shown, with Show 1 more under it.
    let mut rt = runtime_with(shared_layout_state(6), (1280.0, 800.0));
    assert!(present(&rt, "rail-show-more-p-a"));
    focus(&mut rt, "rail-chat-chat-4");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-b"));
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-4"));
}

#[test]
fn rows_take_up_down_and_left_before_the_sidebar_layout_loads() {
    let mut rt = runtime_with(chats_state(2), (1280.0, 800.0));
    assert!(rt.state.session.sidebar.shown().is_none());
    focus(&mut rt, "rail-chat-chat-1");
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-0"));
    press(&mut rt, Key::Left);
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-a"));
}

#[test]
fn e_hands_focus_to_the_next_row_before_the_chat_leaves() {
    let mut rt = runtime_with(shared_layout_state(3), (1280.0, 800.0));
    focus(&mut rt, "rail-chat-chat-1");
    press(&mut rt, Key::Text("e".into()));
    assert!(rt.state.chat_arrange("p-a", "chat-1").expect("arrange").archived);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-2"));
    // The last chat row hands focus to the next row, the next project.
    press(&mut rt, Key::Text("e".into()));
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-b"));
}

/// `n` chats in alpha with the rail collapsed.
fn collapsed(n: usize) -> Runtime<State> {
    let mut s = chats_state(n);
    s.layout.record.rail_expanded = false;
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.frame(0.05);
    rt
}

#[test]
fn the_collapsed_rail_moves_between_project_and_chat_icons() {
    let mut rt = collapsed(2);
    focus(&mut rt, "project-item-p-a");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-0"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("rail-chat-chat-1"));
    press(&mut rt, Key::Left);
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-a"));
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-a"));
}

#[test]
fn down_from_a_folded_group_goes_past_its_projects() {
    let mut s = connected();
    for call in [1, 2, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(read_reply(3, json!({
        "projects": {},
        "groups": [{ "id": "g-1", "name": "Work", "projectIds": ["p-a", "p-b"], "isCollapsed": false }],
        "order": ["p-a", "p-b", "p-c"]
    })));
    s.apply(projects_frame());
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([]))) });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    focus(&mut rt, "rail-group-g-1");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-a"));
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Left);
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("project-item-p-c"));
}
