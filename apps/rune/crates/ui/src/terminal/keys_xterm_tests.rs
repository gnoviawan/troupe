//! The terminal's keys against xterm.js: every key of a US keyboard with every combination of
//! modifiers. `xterm_keys.jsonl` is what xterm.js's own `evaluateKeyboardEvent` returned
//! (`scripts/rune/xterm-keys.ts`).

use rune::{Key, KeyEvent, Mods};
use serde::Deserialize;

use super::keys::{Clip, clip_on, encode_on};

#[derive(Deserialize)]
struct Row {
    mac: bool,
    app: bool,
    key: String,
    shifted: String,
    /// By what is held: 1 Shift, 2 Alt, 4 Ctrl, 8 Meta.
    sent: Vec<Option<String>>,
}

/// The key as Rune delivers it: a window (`map_key_event`) or a browser (`web_key`), where `cmd`
/// is set for ⌘ and for Ctrl on every system.
fn event(row: &Row, held: usize, web: bool) -> KeyEvent {
    let [shift, alt, ctrl, meta] = [1, 2, 4, 8].map(|bit| held & bit != 0);
    let cmd = if web { ctrl || meta } else if row.mac { meta } else { ctrl };
    let mods = Mods { shift, cmd, alt, ctrl, logo: meta };
    let typed = if shift { &row.shifted } else { &row.key };
    let mut chars = typed.chars();
    let key = match (chars.next(), chars.next()) {
        (Some(' '), None) => Key::Text(" ".into()),
        (Some(c), None) if cmd => Key::Command(c.to_ascii_lowercase()),
        (Some(_), None) => Key::Text(typed.clone()),
        _ => match typed.as_str() {
            "Backspace" => Key::Backspace,
            "Tab" => Key::Tab,
            "Enter" => Key::Enter,
            "Escape" => Key::Escape,
            "PageUp" => Key::PageUp,
            "PageDown" => Key::PageDown,
            "End" => Key::End,
            "Home" => Key::Home,
            "ArrowLeft" => Key::Left,
            "ArrowUp" => Key::Up,
            "ArrowRight" => Key::Right,
            "ArrowDown" => Key::Down,
            "Insert" => Key::Insert,
            "Delete" => Key::Delete,
            f => Key::Function(f[1..].parse().expect("a function key")),
        },
    };
    KeyEvent { key, mods }
}

#[test]
fn every_key_sends_what_xterm_sends() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for line in include_str!("xterm_keys.jsonl").lines() {
        let row: Row = serde_json::from_str(line).expect("a row");
        for (held, expected) in row.sent.iter().enumerate() {
            let typed = row.key.chars().count() == 1;
            let expected = match (row.key.as_str(), held) {
                // Troupe's own: a newline that a program can tell from a submit.
                ("Enter", 1) => Some("\n".to_owned()),
                // Option types a character on a Mac. xterm.js leaves it to the browser.
                (_, 2 | 3) if row.mac && typed => Some(if held == 3 { &row.shifted } else { &row.key }.clone()),
                _ => expected.clone(),
            };
            for web in [false, true] {
                let sent = encode_on(&event(&row, held, web), row.app, row.mac).map(|bytes| String::from_utf8(bytes).expect("text"));
                checked += 1;
                if sent == expected {
                    continue;
                }
                let names: Vec<&str> = [(1, "Shift"), (2, "Alt"), (4, "Ctrl"), (8, "Meta")].iter().filter(|(bit, _)| held & bit != 0).map(|(_, name)| *name).collect();
                wrong.push(format!("{}{}{}+{}: {sent:?}, xterm {expected:?}", if row.mac { "mac " } else { "" }, if web { "web " } else { "" }, names.join("+"), row.key));
            }
        }
    }
    assert_eq!(checked, 296 * 16 * 2);
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
}

/// AltGr on Windows holds Ctrl and Alt, and Rune delivers what it typed as text.
#[test]
fn altgr_text_is_sent_as_typed() {
    for t in ["@", "€", "{", "ą"] {
        let mods = Mods { ctrl: true, cmd: true, alt: true, ..Mods::default() };
        let e = KeyEvent { key: Key::Text(t.into()), mods };
        assert_eq!(encode_on(&e, false, false).as_deref(), Some(t.as_bytes()), "{t}");
    }
}

/// On a Mac the copy, paste and select keys are ⌘'s, and Ctrl's go to the program, in a window and
/// in a browser. Elsewhere they are Ctrl's. Shift changes nothing, Alt and Super take them away.
#[test]
fn the_clipboard_keys_follow_the_platform() {
    let row = |mac, key: &str| Row { mac, app: false, key: key.into(), shifted: key.to_uppercase(), sent: Vec::new() };
    for (mac, web, held) in (0..64).map(|n| (n & 1 != 0, n & 2 != 0, n >> 2)) {
        let [shift, alt, ctrl, meta] = [1, 2, 4, 8].map(|bit| held & bit != 0);
        for (key, clip) in [("c", Some(Clip::Copy)), ("v", Some(Clip::Paste)), ("a", Some(Clip::SelectAll)), ("d", None)] {
            let primary = if mac { meta } else { ctrl };
            let expected = clip.filter(|_| primary && !alt);
            assert_eq!(clip_on(&event(&row(mac, key), held, web), mac), expected, "mac {mac}, web {web}, held {held}, {key}");
        }
        let insert = KeyEvent { key: Key::Insert, mods: Mods { shift, cmd: ctrl, alt, ctrl, logo: meta } };
        let expected = match (mac || alt || meta, shift, ctrl) {
            (false, true, false) => Some(Clip::Paste),
            (false, false, true) => Some(Clip::Copy),
            _ => None,
        };
        assert_eq!(clip_on(&insert, mac), expected, "mac {mac}, held {held}, Insert");
    }
}
