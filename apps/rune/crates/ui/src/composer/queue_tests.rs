use rune::{Key, KeyEvent, Mods};

use super::queue::{drag_target, key_target, row_height};
use super::view::phone_newline;

fn key(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

#[test]
fn arrows_on_a_handle_move_one_place_and_stop_at_the_ends() {
    let plain = Mods::default();
    assert_eq!(key_target(&key(Key::Up, plain), 1, 3), Some(0));
    assert_eq!(key_target(&key(Key::Down, plain), 1, 3), Some(2));
    assert_eq!(key_target(&key(Key::Up, plain), 0, 3), None, "the first stays first");
    assert_eq!(key_target(&key(Key::Down, plain), 2, 3), None, "the last stays last");
    let shift = Mods { shift: true, ..Mods::default() };
    assert_eq!(key_target(&key(Key::Up, shift), 1, 3), None);
    assert_eq!(key_target(&key(Key::Left, plain), 1, 3), None);
}

#[test]
fn a_handle_drag_lands_on_the_row_under_the_pointer() {
    let pitch = row_height(false);
    assert_eq!(pitch, 36.0);
    assert_eq!(drag_target(0, 0.0, 3, false), 0);
    assert_eq!(drag_target(0, pitch * 0.4, 3, false), 0, "less than half a row stays");
    assert_eq!(drag_target(0, pitch * 0.6, 3, false), 1, "past the next row's middle");
    assert_eq!(drag_target(2, -pitch * 2.0, 3, false), 0);
    assert_eq!(drag_target(1, pitch * 9.0, 3, false), 2, "clamped to the last place");
    assert_eq!(drag_target(1, -pitch * 9.0, 3, false), 0, "clamped to the first place");
    assert_eq!(drag_target(0, row_height(true), 3, true), 1, "phone rows are taller");
    assert_eq!(drag_target(0, 20.0, 3, false), 1, "20 points pass a desktop row's middle");
    assert_eq!(drag_target(0, 20.0, 3, true), 0, "but not a phone row's");
}

#[test]
fn the_phone_turns_a_plain_return_into_a_new_line_only() {
    assert!(phone_newline(&key(Key::Enter, Mods::default())));
    assert!(phone_newline(&key(Key::Enter, Mods { alt: true, ..Mods::default() })));
    assert!(!phone_newline(&key(Key::Enter, Mods { shift: true, ..Mods::default() })), "the editor's own Shift+Return");
    assert!(!phone_newline(&key(Key::Enter, Mods { cmd: true, ..Mods::default() })), "Cmd+Return still sends");
    assert!(!phone_newline(&key(Key::Enter, Mods { ctrl: true, ..Mods::default() })), "Ctrl+Return still sends");
    assert!(!phone_newline(&key(Key::Up, Mods::default())));
}
