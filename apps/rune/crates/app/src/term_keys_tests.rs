use client::terminal::{Command, Output};
use serde_json::json;
use troupe_protocol::terminal::WebTerminalRequestType;

use super::KEYS;
use crate::tests::present;

/// A phone-sized runtime showing live terminal `pty-1`.
fn phone() -> rune::Runtime<crate::State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.terms.sessions.spawn(41, "p-a", Some(pane));
    s.terminal_output(Output::Reply {
        call: 41,
        result: Ok(json!({ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": "c" })),
    });
    s.session.terms.views.insert(
        "pty-1".into(),
        crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(troupe_term::Term::new(40, 20)))),
    );
    let mut rt = rune::Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn writes(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    rt.state
        .session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WebTerminalRequestType::Write, payload, .. } => payload["data"].as_str().map(str::to_owned),
            _ => None,
        })
        .collect()
}

#[test]
fn the_phone_shows_the_key_bar_under_a_terminal_and_its_keys_write_their_bytes() {
    let mut rt = phone();
    assert!(present(&rt, "terminal-pty-1"), "the phone main area shows the terminal");
    assert!(present(&rt, "terminal-key-bar-pty-1"), "with the key bar under it");
    for (label, bytes, _) in [KEYS[2], KEYS[0]] {
        let (x, y) = rt.find(&format!("terminal-key-{label}")).expect("the key");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        assert_eq!(writes(&rt).last().map(String::as_str), Some(bytes), "{label}");
    }
    let (x, y) = rt.find("terminal-keys-toggle").expect("the toggle");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    assert!(!present(&rt, "terminal-key-Esc"), "the toggle hides the keys");
    assert!(present(&rt, "terminal-keys-paste"), "and keeps Paste");
}

/// A finger's tap on the element keyed `key`.
fn touch_tap(rt: &mut rune::Runtime<crate::State>, key: &str, at: f64) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.touch(1, rune::TouchPhase::Started, x, y, at);
    rt.frame(at + 0.01);
    rt.touch(1, rune::TouchPhase::Ended, x, y, at + 0.05);
    for i in 1..=3 {
        rt.frame(at + 0.05 + 0.02 * f64::from(i));
    }
}

fn typed(rt: &mut rune::Runtime<crate::State>, text: &str, at: f64) {
    for ch in text.chars() {
        rt.key(rune::KeyEvent { key: rune::Key::Text(ch.to_string()), mods: rune::Mods::default() });
    }
    rt.invalidate();
    rt.frame(at);
}

/// React prevents the key bar's pointer-down, so the terminal keeps the keyboard: typing after
/// a tap on a key still reaches the PTY (#2700).
#[test]
fn a_key_bar_tap_leaves_the_keyboard_with_the_terminal() {
    let mut rt = phone();
    touch_tap(&mut rt, "terminal-surface-pty-1", 0.1);
    assert_eq!(rt.presented_focus_key(), Some("terminal-surface-pty-1"));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("x");
    rt.use_clipboard(&clipboard);
    for (i, key) in ["terminal-key-←", "terminal-keys-paste", "terminal-keys-toggle"].into_iter().enumerate() {
        let at = 0.3 + 0.3 * i as f64;
        touch_tap(&mut rt, key, at);
        typed(&mut rt, "Z", at + 0.2);
        assert_eq!(rt.presented_focus_key(), Some("terminal-surface-pty-1"), "after {key}");
        assert_eq!(writes(&rt).last().map(String::as_str), Some("Z"), "typing after {key} reaches the PTY");
    }
}

/// One tap on Paste pastes the clipboard once, and the Enter typed next runs it: the Paste
/// button must not keep the keyboard, where Enter would press it again (#2700).
#[test]
fn one_tap_on_paste_then_enter_pastes_once_and_runs_it() {
    let mut rt = phone();
    touch_tap(&mut rt, "terminal-surface-pty-1", 0.1);
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("echo phone-qa-pasted");
    rt.use_clipboard(&clipboard);
    touch_tap(&mut rt, "terminal-keys-paste", 0.3);
    let enter = rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() };
    rt.key(enter.clone());
    rt.key_up(enter);
    for i in 1..=4 {
        rt.frame(0.5 + 0.02 * f64::from(i));
    }
    let sent = writes(&rt);
    assert_eq!(sent.iter().filter(|w| w.as_str() == "echo phone-qa-pasted").count(), 1, "{sent:?}");
    assert_eq!(sent.first().map(String::as_str), Some("echo phone-qa-pasted"), "{sent:?}");
    assert_eq!(sent.len(), 2, "then Enter reaches the PTY: {sent:?}");
}
