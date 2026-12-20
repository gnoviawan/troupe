//! The root turns the pointing hand on for every pressable (`Cx::press_cursor`). Surfaces that
//! take a press only to focus a pane or a field are no controls: they keep the arrow, or the
//! I-beam where a press types (December 2026 UI audit, B1 follow-up).
use rune::{Cursor, Runtime};

use crate::State;

fn at(rt: &mut Runtime<State>, x: f32, y: f32) -> Cursor {
    rt.pointer_move(x, y);
    let now = rt.state.now;
    rt.frame(now + 0.2);
    rt.cursor()
}

fn centre(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"));
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

#[test]
fn only_controls_show_the_hand_in_an_empty_chat() {
    let mut rt = crate::chat_strips_tests::chat();
    let (x, y) = centre(&rt, "rail-new-chat");
    assert_eq!(at(&mut rt, x, y), Cursor::Pointer, "a rail row is a control");
    let (x, y) = centre(&rt, "tab-chat-chat-1");
    assert_eq!(at(&mut rt, x, y), Cursor::Pointer, "a tab is a control");
    // The pane's empty stage above the greeting: a press there only focuses the pane.
    assert_eq!(at(&mut rt, 740.0, 120.0), Cursor::Default, "the pane body keeps the arrow");
    let (x, y) = centre(&rt, "launcher-question");
    assert_ne!(at(&mut rt, x, y), Cursor::Pointer, "the greeting is no control");
    // The field's padding row: a press there types into the field.
    let (x, _) = centre(&rt, "composer-chat-chat-1-row");
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-chat-chat-1-row")).expect("the row").rect;
    assert_eq!(at(&mut rt, x, row[1] + 4.0), Cursor::Text, "around the field reads as the field");
}
