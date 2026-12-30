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

/// Ctrl+Shift+C and +V copy and paste as in other terminals, and Ctrl+Insert and Shift+Insert do
/// the same. None of them reaches the program: Ctrl+Shift+C must not interrupt it.
#[test]
#[cfg(not(target_os = "macos"))]
fn the_other_copy_and_paste_keys_never_reach_the_program() {
    use rune::{Key, KeyEvent, Mods};
    let mut rt = phone();
    touch_tap(&mut rt, "terminal-surface-pty-1", 0.1);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let ctrl = Mods { ctrl: true, cmd: true, ..Mods::default() };
    let ctrl_shift = Mods { shift: true, ..ctrl };
    let mut at = 0.2;
    let mut press = |rt: &mut rune::Runtime<crate::State>, key: Key, mods: Mods| {
        rt.key(KeyEvent { key: key.clone(), mods });
        rt.key_up(KeyEvent { key, mods });
        // The clipboard answers a frame later.
        for _ in 0..4 {
            at += 0.05;
            rt.frame(at);
        }
    };
    let before = writes(&rt).len();
    // Nothing is selected, so nothing is copied, and the program isn't interrupted.
    press(&mut rt, Key::Command('c'), ctrl_shift);
    press(&mut rt, Key::Command('d'), ctrl_shift);
    press(&mut rt, Key::Insert, ctrl);
    assert_eq!(writes(&rt).len(), before, "{:?}", writes(&rt));

    rt.update_if(|s, _| {
        s.session.terms.views["pty-1"].cells.lock().unwrap().advance(b"some output");
        true
    });
    for (key, mods) in [(Key::Command('c'), ctrl_shift), (Key::Insert, ctrl)] {
        clipboard.set_text("old");
        rt.update_if(|s, _| {
            s.session.terms.views.get_mut("pty-1").unwrap().selection = None;
            true
        });
        press(&mut rt, Key::Command('a'), ctrl);
        press(&mut rt, key.clone(), mods);
        let copied = clipboard.text().map(|text| text.to_string()).unwrap_or_default();
        assert!(copied.contains("some output"), "{key:?} copies: {copied:?}");
    }
    assert_eq!(writes(&rt).len(), before, "{:?}", writes(&rt));

    clipboard.set_text("pasted");
    for (key, mods) in [(Key::Command('v'), ctrl_shift), (Key::Insert, Mods { shift: true, ..Mods::default() })] {
        press(&mut rt, key.clone(), mods);
        assert_eq!(writes(&rt).last().map(String::as_str), Some("pasted"), "{key:?} pastes");
    }
    assert_eq!(writes(&rt).len(), before + 2);

    // Plain Ctrl+C with nothing selected still interrupts.
    rt.update_if(|s, _| {
        s.session.terms.views.get_mut("pty-1").unwrap().selection = None;
        true
    });
    press(&mut rt, Key::Command('c'), ctrl);
    assert_eq!(writes(&rt).last().map(String::as_str), Some("\u{3}"));
}

/// `--mobile-dock-height`: the stack stands above whatever is docked at the bottom.
#[test]
fn a_toast_on_the_phone_leaves_the_key_bar_free() {
    let mut rt = phone();
    let bar = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(super::BAR)).expect("the key bar").rect;
    rt.update_if(|s, _| {
        s.toasts.push(s.now, ui::overlay::ToastKind::Error, "Could not save", None);
        true
    });
    for n in 0..20 {
        rt.frame(0.1 + f64::from(n) * 0.05);
    }
    let card = format!("toast{}", rt.state.toasts.visible()[0].id);
    let toast = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(&card)).expect("the toast's card").rect;
    assert!(toast[1] + toast[3] <= bar[1], "{toast:?} over {bar:?}");
    assert!(toast[1] > 400.0, "and not far above it: {toast:?}");
}
