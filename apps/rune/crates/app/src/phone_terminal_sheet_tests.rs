use client::terminal::{Command, Output};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use troupe_protocol::terminal::WebTerminalRequestType;

use super::{RENAME_FIELD, TERMINAL_SHEET};
use crate::State;
use crate::tests::{present, tap};

/// Spawn reply `call` makes `id` a live terminal tab in the active pane.
fn spawned(s: &mut State, call: u64, id: &str) {
    let pane = s.workspace.tree().active_pane_id.clone();
    s.terms.sessions.spawn(call, "p-a", Some(pane));
    s.terminal_output(Output::Reply {
        call,
        result: Ok(json!({ "id": id, "shell": "bash", "cwd": "/a", "pid": 10, "cols": 40, "rows": 20, "claim": "c" })),
    });
}

/// A phone showing project `p-a` with terminal `pty-1` on screen.
fn phone() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    spawned(&mut s, 41, "pty-1");
    s.terms.names.insert("pty-1".into(), "build".into());
    let mut rt = Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

/// `phone()` with the terminal actions sheet open from the header.
fn sheet() -> Runtime<State> {
    let mut rt = phone();
    tap(&mut rt, "phone-more-button");
    rt.frame(0.3);
    rt
}

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label)
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn typed(rt: &mut Runtime<State>, words: &str) {
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::default(),
    });
    for ch in words.chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.6);
}

#[test]
fn over_a_terminal_the_header_opens_terminal_actions_not_more() {
    let mut rt = phone();
    assert_eq!(
        label(&rt, "phone-more-button").as_deref(),
        Some("Terminal actions")
    );
    tap(&mut rt, "phone-more-button");
    assert!(
        rt.state.overlays.is_open(TERMINAL_SHEET),
        "the terminal sheet opens"
    );
    assert!(
        !rt.state.overlays.is_open(crate::phone::MORE),
        "not the header More sheet"
    );
}

#[test]
fn away_from_a_terminal_the_header_button_is_more() {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply {
        call: 7,
        result: Ok(None),
    });
    s.apply(client::ws::Output::Reply {
        call: 8,
        result: Ok(None),
    });
    let mut rt = crate::tests::runtime_with(s, (390.0, 844.0));
    assert_eq!(label(&rt, "phone-more-button").as_deref(), Some("More"));
    tap(&mut rt, "phone-more-button");
    assert!(rt.state.overlays.is_open(crate::phone::MORE));
    assert!(!rt.state.overlays.is_open(TERMINAL_SHEET));
}

#[test]
fn the_sheet_lists_the_terminal_rows_in_reacts_order() {
    let rt = sheet();
    let shown = texts(&rt);
    assert!(
        shown.iter().any(|t| t == "build"),
        "the title is the terminal's name"
    );
    assert!(
        !present(&rt, "terminal-sheet-exit-code"),
        "no exit code before a command has exited"
    );
    let order = [
        "terminal-sheet-rename-row",
        "terminal-sheet-restart",
        "terminal-sheet-history",
        "terminal-sheet-git",
        "terminal-sheet-files",
        "terminal-sheet-palette",
        "terminal-sheet-project-settings",
        "terminal-sheet-bug",
        "terminal-sheet-divider",
        "terminal-sheet-close",
    ];
    let ys: Vec<f32> = order
        .iter()
        .map(|k| rt.find(k).unwrap_or_else(|| panic!("no {k}")).1)
        .collect();
    assert!(
        ys.windows(2).all(|w| w[0] < w[1]),
        "rows top to bottom: {ys:?}"
    );
    assert_eq!(
        label(&rt, "terminal-sheet-close").as_deref(),
        Some("Close terminal")
    );
    assert!(
        !shown.iter().any(|t| t == "New terminal"),
        "the header ✎ already is New terminal"
    );
}

#[test]
fn the_last_exit_code_shows_once_a_command_has_exited() {
    let mut rt = sheet();
    rt.update_if(|s, _| {
        s.terms.sessions.exit_code_changed("pty-1", 2);
        true
    });
    rt.frame(0.5);
    assert!(present(&rt, "terminal-sheet-exit-code"));
    assert!(texts(&rt).iter().any(|t| t == "Last exit code 2"));
}

#[test]
fn restart_starts_a_fresh_shell_and_closes_the_sheet() {
    let mut rt = sheet();
    let spawns = |rt: &Runtime<State>| {
        rt.state
            .terms
            .sent
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    Command::Call {
                        kind: WebTerminalRequestType::Spawn,
                        ..
                    }
                )
            })
            .count()
    };
    let before = spawns(&rt);
    tap(&mut rt, "terminal-sheet-restart");
    assert_eq!(spawns(&rt), before + 1, "a new shell is asked for");
    assert!(
        rt.state.terms.restarts.values().any(|old| old == "pty-1"),
        "to take pty-1's place"
    );
    assert!(!rt.state.overlays.is_open(TERMINAL_SHEET));
}

#[test]
fn command_history_opens_its_modal() {
    let mut rt = sheet();
    tap(&mut rt, "terminal-sheet-history");
    assert!(rt.state.overlays.is_open(crate::command_history::KEY));
    assert!(!rt.state.overlays.is_open(TERMINAL_SHEET));
}

#[test]
fn rename_saves_on_return_and_closes_the_sheet() {
    let mut rt = sheet();
    tap(&mut rt, "terminal-sheet-rename-row");
    assert!(
        present(&rt, RENAME_FIELD),
        "the field takes the row's place"
    );
    assert_eq!(label(&rt, RENAME_FIELD).as_deref(), Some("Rename build"));
    typed(&mut rt, "  server  ");
    key(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.terms.names.get("pty-1").map(String::as_str),
        Some("server"),
        "trimmed"
    );
    assert!(!rt.state.overlays.is_open(TERMINAL_SHEET));
}

#[test]
fn a_blank_rename_keeps_the_sheet_open_and_the_name() {
    let mut rt = sheet();
    tap(&mut rt, "terminal-sheet-rename-row");
    typed(&mut rt, "   ");
    key(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.terms.names.get("pty-1").map(String::as_str),
        Some("build")
    );
    assert!(
        rt.state.overlays.is_open(TERMINAL_SHEET),
        "blank keeps the sheet open"
    );
    assert!(!present(&rt, RENAME_FIELD), "and the row comes back");
    assert!(present(&rt, "terminal-sheet-rename-row"));
}

#[test]
fn escape_drops_the_rename_and_closes_the_sheet() {
    let mut rt = sheet();
    tap(&mut rt, "terminal-sheet-rename-row");
    typed(&mut rt, "nope");
    key(&mut rt, Key::Escape);
    assert_eq!(
        rt.state.terms.names.get("pty-1").map(String::as_str),
        Some("build")
    );
    assert!(!rt.state.overlays.is_open(TERMINAL_SHEET));
    assert!(rt.state.phone.terminal_rename.is_none());
}

#[test]
fn closing_the_sheet_or_choosing_a_row_keeps_an_open_rename() {
    let mut rt = sheet();
    tap(&mut rt, "terminal-sheet-rename-row");
    typed(&mut rt, "one");
    rt.frame(0.4);
    rt.update_if(|s, _| s.close_top());
    assert_eq!(
        rt.state.terms.names.get("pty-1").map(String::as_str),
        Some("one"),
        "back closes the sheet as a blur would"
    );
    rt.frame(0.6);
    tap(&mut rt, "phone-more-button");
    rt.frame(0.9);
    tap(&mut rt, "terminal-sheet-rename-row");
    typed(&mut rt, "two");
    rt.frame(1.0);
    tap(&mut rt, "terminal-sheet-palette");
    assert_eq!(
        rt.state.terms.names.get("pty-1").map(String::as_str),
        Some("two"),
        "another row's tap keeps it too"
    );
}

#[test]
fn close_terminal_goes_through_the_close_confirm() {
    let mut rt = sheet();
    tap(&mut rt, "terminal-sheet-close");
    assert!(!rt.state.overlays.is_open(TERMINAL_SHEET));
    assert!(
        present(&rt, "close-terminal-dialog"),
        "confirmTerminalClose is on by default: Close Terminal asks"
    );
    rt.update_if(|s, _| {
        s.confirm_terminal_close();
        true
    });
    rt.frame(0.5);
    assert!(
        crate::phone_terminal_sheet::shown_terminal(&rt.state).is_none(),
        "the tab closed"
    );
}

/// The app's real poll, as a frame runs it after input.
fn poll(rt: &mut Runtime<State>) {
    let now = rt.state.now + 0.1;
    rt.update_if(|s, tx| {
        crate::poll(s, now, tx);
        true
    });
    rt.frame(now);
}

#[test]
fn the_exit_code_reads_at_the_phone_text_floor() {
    let mut rt = sheet();
    rt.update_if(|s, _| {
        s.terms.sessions.exit_code_changed("pty-1", 1);
        true
    });
    rt.frame(0.5);
    let line = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Last exit code 1") && !e.exiting)
        .expect("the exit code");
    assert!(
        line.rect[3] >= 24.0,
        "text-xs is 15/24 on a touch phone, got a {} pt line",
        line.rect[3]
    );
}

#[test]
fn the_sheet_leaves_the_back_stack_once_no_terminal_shows() {
    let mut rt = sheet();
    assert!(rt.state.overlays.is_open(TERMINAL_SHEET));
    // A notification opens a chat (or a file) over the terminal without closing the sheet.
    rt.update_if(|s, _| {
        s.workspace.step(model::workspace::Event::AddEditorTab(
            "/w/alpha/a.md".into(),
            None,
        ));
        true
    });
    poll(&mut rt);
    assert!(
        !rt.state.overlays.is_open(TERMINAL_SHEET),
        "no invisible sheet stays for Back to close"
    );
}
