use super::*;
use crate::tests::showing_alpha;

#[test]
fn the_browser_keeps_only_the_keys_it_pastes_on() {
    let v = WebKey { key: "v", ..WebKey::default() };
    let insert = WebKey { key: "Insert", ..WebKey::default() };
    for (key, mac, other) in [
        (WebKey { ctrl: true, ..v }, false, true),
        (WebKey { meta: true, ..v }, true, false),
        (WebKey { key: "V", ctrl: true, shift: true, ..v }, false, true),
        (WebKey { shift: true, ..insert }, false, true),
        (insert, false, false),
        (WebKey { ctrl: true, ..insert }, false, false),
        (WebKey { ctrl: true, alt: true, ..v }, false, false),
        (WebKey { key: "c", ctrl: true, ..v }, false, false),
        (v, false, false),
    ] {
        assert_eq!((pastes(key, true, [false; 2]), pastes(key, false, [false; 2])), (mac, other), "{key:?}");
    }
}

#[test]
fn a_paste_is_for_the_terminal_with_the_keyboard() {
    assert_eq!(focused_terminal(Some("terminal-surface-pty-1")), Some("pty-1"));
    // The command editor's own field takes the browser's paste itself.
    let field = crate::command_editor::field_key("pty-1");
    for key in [None, Some("chat-composer"), Some("terminal-find-bar-pty-1"), Some(field.as_str())] {
        assert_eq!(focused_terminal(key), None, "{key:?}");
    }
}

/// A program that asked for paste markers gets them, and a paste that arrives after its terminal
/// closed goes nowhere.
#[test]
fn the_browsers_paste_reaches_the_program_as_ctrl_v_does() {
    let mut s = showing_alpha();
    for call in [8, 9] {
        s.apply(client::ws::Output::Reply { call, result: Ok(None) });
    }
    let pane = s.session.workspace.tree().active_pane_id.clone();
    s.session.terms.sessions.spawn(41, "p-a", Some(pane));
    s.terminal_output(client::terminal::Output::Reply {
        call: 41,
        result: Ok(serde_json::json!({ "id": "pty-1", "shell": "bash", "cwd": "/a", "pid": 10, "cols": 60, "rows": 20, "claim": "c" })),
    });
    let mut term = troupe_term::Term::new(20, 5);
    term.advance(b"\x1b[?2004h");
    s.session.terms.views.insert("pty-1".into(), crate::terminal::TermView::new(std::sync::Arc::new(std::sync::Mutex::new(term))));
    assert!(!s.paste_into_terminals(vec![]));
    assert!(s.paste_into_terminals(vec![("pty-gone".into(), "no".into()), ("pty-1".into(), "one\ntwo".into())]));
    let sent: Vec<_> = s.session.terms.sent.iter().filter_map(|c| match c {
        client::terminal::Command::Call { kind: troupe_protocol::terminal::WebTerminalRequestType::Write, payload, .. } => Some((payload["terminalId"].clone(), payload["data"].clone())),
        _ => None,
    }).collect();
    assert_eq!(sent, [("pty-1".into(), "\x1b[200~one\rtwo\x1b[201~".into())]);
}

/// The user's own shortcut wins over the paste, as it does where Rune reads the clipboard.
#[test]
fn a_shortcut_on_the_paste_key_keeps_it() {
    use model::shortcuts::Event;
    let mut s = showing_alpha();
    assert_eq!(s.paste_keys_held(), [false, false]);
    let id = s.shortcuts.shortcuts.0[0].0.clone();
    for (bound, held) in [("ctrl+v", [true, false]), ("ctrl+shift+v", [false, true])] {
        model::shortcuts::step(&mut s.shortcuts, Event::UpdateShortcut(id.clone(), bound.into()));
        assert_eq!(s.paste_keys_held(), held, "{bound}");
        let v = |shift| WebKey { key: if shift { "V" } else { "v" }, ctrl: true, shift, ..WebKey::default() };
        assert_eq!([false, true].map(|shift| pastes(v(shift), false, held)), held.map(|h| !h), "{bound}");
    }
    let insert = WebKey { key: "Insert", shift: true, ..WebKey::default() };
    assert!(pastes(insert, false, [true, true]));
}
