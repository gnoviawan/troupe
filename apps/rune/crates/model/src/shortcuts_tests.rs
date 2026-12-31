use super::*;

fn key(key: &str, ctrl: bool, alt: bool) -> KeyEvent {
    KeyEvent {
        key: key.into(),
        code: String::new(),
        ctrl_key: ctrl,
        alt_key: alt,
        ..KeyEvent::default()
    }
}

#[test]
fn web_defaults_fire_by_their_alt_binding() {
    let state = State::new(Platform::default());
    assert_eq!(find_match(&state, &key("t", false, true)).map(|s| s.id.as_str()), Some("newTerminal"));
    assert_eq!(find_match(&state, &key("b", true, false)).map(|s| s.id.as_str()), Some("sidebarToggle"));
    assert!(find_match(&state, &key("t", true, false)).is_none(), "ctrl+t is the browser's on the web");
}

#[test]
fn a_rebound_shortcut_fires_on_its_new_keys_only() {
    let mut state = State::new(Platform::default());
    step(&mut state, Event::UpdateShortcut("sidebarToggle".into(), "alt+j".into()));
    assert_eq!(find_match(&state, &key("j", false, true)).map(|s| s.id.as_str()), Some("sidebarToggle"));
    assert!(find_match(&state, &key("b", true, false)).is_none());
}

#[test]
fn a_saved_record_merges_over_the_defaults() {
    let saved = serde_json::json!({
        "sidebarToggle": { "id": "sidebarToggle", "customKey": "alt+j" },
        "gone": { "id": "gone", "customKey": "alt+g" }
    });
    let merged = Shortcuts::merged(&saved, Platform::default());
    assert_eq!(merged.0.len(), 25);
    assert_eq!(merged.get("sidebarToggle").unwrap().active_key(), "alt+j");
    assert_eq!(merged.get("zoomIn").unwrap().active_key(), "alt+=");
    assert!(merged.get("gone").is_none());
}

/// On a Mac the bindings written with Ctrl fire with Cmd, and Ctrl alone is the shell's.
#[test]
fn on_a_mac_cmd_fires_the_bindings_and_ctrl_stays_with_the_shell() {
    let mac = Platform { mac: true, desktop: true };
    let press = |name: &str, ctrl_key, meta_key| KeyEvent { key: name.into(), ctrl_key, meta_key, ..KeyEvent::default() };
    for (letter, binding) in [("w", "ctrl+w"), ("k", "ctrl+k"), ("r", "ctrl+r")] {
        assert!(matches_shortcut(&press(letter, false, true), binding, mac), "Cmd+{letter}");
        assert!(!matches_shortcut(&press(letter, true, false), binding, mac), "Ctrl+{letter} is the shell's");
        assert!(!matches_shortcut(&press(letter, false, true), binding, Platform { mac: false, desktop: true }), "no Mac");
    }
    let both = press("t", true, true);
    assert_eq!(normalize_key_event(&both, mac), "ctrl+cmd+t");
    assert!(matches_shortcut(&both, "cmd+ctrl+t", mac));
    assert!(!matches_shortcut(&both, "ctrl+t", mac) && !matches_shortcut(&both, "cmd+t", mac));
    assert!(!matches_shortcut(&press("t", false, true), "cmd+ctrl+t", mac));
    // What Cmd+W does in the desktop app.
    let state = State::new(mac);
    assert_eq!(find_match(&state, &press("w", false, true)).map(|s| s.active_key()), Some("ctrl+w"));
}
