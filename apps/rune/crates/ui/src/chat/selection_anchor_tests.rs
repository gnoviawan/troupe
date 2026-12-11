use super::*;

#[test]
fn the_button_floats_over_the_selection_and_stays_inside_the_list() {
    let list = [100.0, 50.0, 600.0, 400.0];
    // Two lines in the middle: centred over them, above the first.
    let at = anchor(&[[300.0, 200.0, 100.0, 16.0], [200.0, 216.0, 60.0, 16.0]], list, BUTTON_HEIGHT).unwrap();
    assert_eq!(at, (300.0, 200.0 - BUTTON_HEIGHT - 6.0));
    // Near the top: under the selection instead.
    assert_eq!(anchor(&[[300.0, 60.0, 20.0, 16.0]], list, BUTTON_HEIGHT), Some((310.0, 82.0)));
    // At the left edge: pulled in by the inset.
    assert_eq!(anchor(&[[100.0, 300.0, 10.0, 16.0]], list, BUTTON_HEIGHT).unwrap().0, 100.0 + EDGE_INSET);
    // A list narrower than the bar: centred in it.
    assert_eq!(anchor(&[[120.0, 300.0, 10.0, 16.0]], [100.0, 50.0, 300.0, 400.0], BUTTON_HEIGHT).unwrap().0, 250.0);
    // Scrolled away, or nothing selected.
    assert_eq!(anchor(&[[300.0, 500.0, 10.0, 16.0]], list, BUTTON_HEIGHT), None);
    assert_eq!(anchor(&[], list, BUTTON_HEIGHT), None);
}

#[test]
fn the_shortcut_is_cmd_l_on_the_mac_and_ctrl_l_elsewhere() {
    let key = |ctrl: bool, cmd: bool, shift: bool| KeyEvent {
        key: rune::Key::Command('l'),
        mods: rune::Mods { ctrl, cmd, shift, ..rune::Mods::default() },
    };
    // macOS: Cmd+L, not Ctrl+L.
    assert!(is_add_shortcut(&key(false, true, false), true));
    assert!(!is_add_shortcut(&key(true, false, false), true));
    // Elsewhere Ctrl reports `cmd` with it.
    assert!(is_add_shortcut(&key(true, true, false), false));
    assert!(!is_add_shortcut(&key(true, true, true), false), "Shift+Ctrl+L is not it");
    assert!(!is_add_shortcut(&key(false, false, false), false));
    assert_eq!(shortcut_label(false), "Ctrl+L");
}
