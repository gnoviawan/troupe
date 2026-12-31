use client::ws::Command;
use model::shortcuts;
use rune::{Key, KeyEvent, Mods, Tx};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{loaded, read_reply, runtime_with};

/// The Rune key event the desktop build gets for a binding such as `ctrl+shift+p`. Off macOS
/// Ctrl also sets `cmd`. On macOS a `ctrl` binding fires from Cmd (Control alone belongs to the
/// shell), so the press holds Cmd. A letter with Cmd held arrives as `Key::Command`.
fn press(binding: &str) -> KeyEvent {
    let mac = super::platform().mac;
    let mut mods = Mods::default();
    let mut name = "";
    for part in binding.split('+') {
        match part {
            "ctrl" => {
                mods.ctrl = !mac;
                mods.cmd = true;
            }
            "shift" => mods.shift = true,
            "alt" => mods.alt = true,
            other => name = other,
        }
    }
    let key = match name {
        "pagedown" => Key::PageDown,
        "pageup" => Key::PageUp,
        "enter" => Key::Enter,
        "delete" => Key::Delete,
        "f2" => Key::Function(2),
        n if n.len() == 1 && mods.cmd && n.chars().all(|c| c.is_ascii_alphabetic()) => {
            Key::Command(n.chars().next().unwrap_or('a'))
        }
        n => Key::Text(n.to_owned()),
    };
    KeyEvent { key, mods }
}

fn key(s: &mut State, ev: &KeyEvent) -> bool {
    let mut tx = Tx::default();
    super::on_key(s, ev, &mut tx)
}

fn shortcut_writes(s: &State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::StoreWrite,
                payload,
                ..
            } if payload["key"] == "shared/lww/settings/keyboard-shortcuts" => {
                Some(payload.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn every_default_shortcut_fires_its_action_once() {
    let mut s = loaded();
    let defaults = shortcuts::defaults(s.shortcuts.platform).0;
    assert_eq!(defaults.len(), 25);
    for (id, shortcut) in &defaults {
        if shortcut.default_key.is_empty() {
            continue;
        }
        s.overlays = ui::overlay::Overlays::default();
        s.keys.fired.clear();
        assert!(
            key(&mut s, &press(&shortcut.default_key)),
            "{id} ({}) was not claimed",
            shortcut.default_key
        );
        assert_eq!(
            s.keys.fired,
            [id.as_str()],
            "{} fired the wrong action",
            shortcut.default_key
        );
    }
}

#[test]
fn the_sidebar_shortcut_collapses_the_rail_and_the_theme_shortcut_opens_the_picker() {
    let mut s = loaded();
    assert!(s.layout.record.rail_expanded);
    key(&mut s, &press("ctrl+b"));
    assert!(!s.layout.record.rail_expanded);
    key(&mut s, &press("ctrl+alt+b"));
    assert!(s.layout.record.side_panel_visible);
    let theme = shortcuts::defaults(s.shortcuts.platform)
        .0
        .into_iter()
        .find(|(id, _)| id == "colorThemePicker")
        .map(|(_, sc)| sc.default_key);
    key(&mut s, &press(&theme.unwrap_or_default()));
    assert_eq!(s.overlays.top(), Some(crate::theme_picker::KEY));
    key(
        &mut s,
        &KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        },
    );
    assert_eq!(s.overlays.top(), None);
}

#[test]
fn a_rebinding_is_saved_and_a_fresh_client_reads_it_back() {
    let mut s = loaded();
    s.keys.recording = Some("sidebarToggle".to_owned());
    key(&mut s, &press("ctrl+shift+y"));
    assert_eq!(s.keys.recording, None);
    let saved = shortcut_writes(&s);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["baseRevision"], json!(0));
    let data = saved[0]["value"]["data"].clone();
    // macOS records the Cmd chord as `cmd`, which then fires from Cmd alone.
    let chord = if super::platform().mac {
        "cmd+shift+y"
    } else {
        "ctrl+shift+y"
    };
    assert_eq!(data["sidebarToggle"]["customKey"], json!(chord));

    let mut fresh = crate::tests::connected();
    fresh.apply(read_reply(5, data));
    assert_eq!(
        fresh
            .shortcuts
            .shortcuts
            .get("sidebarToggle")
            .map(|sc| sc.active_key().to_owned()),
        Some(chord.to_owned())
    );
    fresh.keys.fired.clear();
    key(&mut fresh, &press("ctrl+shift+y"));
    assert_eq!(fresh.keys.fired, ["sidebarToggle"]);
    key(&mut fresh, &press("ctrl+b"));
    assert_eq!(
        fresh.keys.fired,
        ["sidebarToggle"],
        "the old binding no longer fires"
    );
}

#[test]
fn a_chord_another_shortcut_holds_asks_before_it_rebinds() {
    let mut s = loaded();
    s.keys.recording = Some("sidebarToggle".to_owned());
    key(&mut s, &press("f2"));
    let conflict = s.keys.conflict.clone();
    assert_eq!(
        conflict,
        Some((
            "sidebarToggle".to_owned(),
            "f2".to_owned(),
            "Rename file".to_owned()
        ))
    );
    assert!(shortcut_writes(&s).is_empty());
    key(
        &mut s,
        &KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        },
    );
    assert_eq!(
        (s.keys.recording.as_deref(), s.keys.conflict.as_ref()),
        (None, None)
    );
}

#[test]
fn a_rail_collapsed_on_load_expands_from_its_shortcut() {
    let mut s = crate::tests::connected();
    s.apply(read_reply(
        1,
        json!({ "version": 3, "railExpanded": false }),
    ));
    for call in 2..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(crate::tests::projects_frame());
    assert!(!s.layout.record.rail_expanded);
    key(&mut s, &press("ctrl+b"));
    assert!(s.layout.record.rail_expanded);
}

/// #2525 item 19: the web build leaves Command history unbound; the Shortcut menu shows "Not
/// set" as plain text instead of an empty 88 px keycap.
#[test]
fn an_unbound_shortcut_in_the_menu_shows_not_set_without_a_keycap() {
    let mut s = loaded();
    let (_, command_history) = s
        .shortcuts
        .shortcuts
        .0
        .iter_mut()
        .find(|(id, _)| id == "commandHistory")
        .expect("Command history is a default shortcut");
    command_history.default_key.clear();
    command_history.custom_key = None;
    s.overlays.open(super::MENU);
    let rt = runtime_with(s, (1280.0, 800.0));
    let elements = rt.elements();
    let cell = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("record-commandHistory"))
        .expect("the menu's Command history row");
    assert!(cell.border_color.is_none(), "no keycap edge around an unbound shortcut");
    assert_eq!([cell.inset[0], cell.inset[2]], [4.0, 4.0], "Not set keeps React's px-1 (4 px)");
    assert!(
        elements.iter().any(|e| e.path.starts_with(&cell.path) && e.text.as_deref() == Some("Not set")),
        "the row says Not set"
    );
}

/// Ctrl+K clears a line in a shell and opens the palette in the app: in a terminal the app's shortcut wins. A key the app
/// has no use for goes to the shell.
#[cfg(not(target_os = "macos"))]
#[test]
fn in_a_terminal_an_app_shortcut_fires_and_every_other_ctrl_key_reaches_the_shell() {
    let mut rt = crate::term_select::tests::shown(b"$ ");
    rt.update_if(|s, _| {
        s.session.terms.sessions.spawn(41, "p-a", None);
        let shell = json!({ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 80, "rows": 24, "claim": "c" });
        s.terminal_output(client::terminal::Output::Reply { call: 41, result: Ok(shell) });
        true
    });
    let bound: Vec<String> = shortcuts::defaults(rt.state.shortcuts.platform).0.into_iter().map(|(_, s)| s.default_key).collect();
    assert!(bound.contains(&"ctrl+k".to_owned()) && !bound.contains(&"ctrl+e".to_owned()), "{bound:?}");
    let written = |s: &State| {
        let data = |c: &client::terminal::Command| match c {
            client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Write, payload, .. } => {
                payload["data"].as_str().map(str::to_owned)
            }
            _ => None,
        };
        s.session.terms.sent.iter().filter_map(data).collect::<String>()
    };
    let (x, y) = rt.find("terminal-surface-pty-1").expect("the terminal");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    assert_eq!(rt.presented_focus_key(), Some("terminal-surface-pty-1"));
    // As the window does it: the focused terminal hears the key first, and the app what it leaves.
    let send = |rt: &mut rune::Runtime<State>, binding: &str| {
        let before = written(&rt.state);
        rt.key(press(binding));
        if written(&rt.state) == before {
            rt.update_if(|s, tx| super::on_key(s, &press(binding), tx));
        }
        rt.frame(0.1);
    };
    send(&mut rt, "ctrl+e");
    assert_eq!(written(&rt.state), "\u{5}", "Ctrl+E goes to the shell");
    assert!(rt.state.keys.fired.is_empty(), "and fires nothing: {:?}", rt.state.keys.fired);
    send(&mut rt, "ctrl+k");
    assert_eq!(rt.state.keys.fired.len(), 1, "Ctrl+K fires its shortcut");
    assert!(rt.state.overlays.top().is_some(), "the palette is open");
    assert_eq!(written(&rt.state), "\u{5}", "and the shell never sees it");
}
