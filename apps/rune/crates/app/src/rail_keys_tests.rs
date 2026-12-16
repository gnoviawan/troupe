//! Keyboard navigation of the rail's rows (`RailProjectChats.test.tsx` and
//! `ProjectSidebar.test.tsx` cover React).

use rune::{Key, KeyEvent, Mods, Runtime};

use crate::State;
use crate::tests::{present, runtime_with, shared_layout_state};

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
