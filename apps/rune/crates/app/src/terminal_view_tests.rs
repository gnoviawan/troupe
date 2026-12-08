use client::terminal::{Command, Output};
use troupe_protocol::terminal::{WebTerminalEventPayload, WebTerminalRequestType};
use ui::terminal::interrupted::{BODY, RECONNECT, TITLE};

/// Whether the screen shows `line` (and it is not leaving).
fn shows(rt: &rune::Runtime<crate::State>, line: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(line))
}

/// A shown terminal whose session `pty-1` is live in pane `pane`.
fn live() -> rune::Runtime<crate::State> {
    let mut rt = crate::term_select::tests::shown(b"$ exit\r\n");
    rt.update_if(|s, _| {
        s.terms.sessions.spawn(1, "p-a", None);
        let pty = model::terminal::Spawned {
            id: "pty-1".into(),
            shell: "bash".into(),
            cwd: "/a".into(),
            pid: 10,
            cols: 80,
            rows: 24,
            claim: "c".into(),
        };
        s.terms.sessions.spawned(1, pty);
        true
    });
    rt.frame(0.1);
    rt
}

fn spawns(rt: &rune::Runtime<crate::State>) -> usize {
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
}

/// React `ConnectedTerminal.tsx:1767-1771,1965-2005`: when the PTY exits the pane shows
/// "Session Interrupted", and "Reconnect Session" restarts the terminal in its place.
#[test]
fn an_exited_pty_shows_session_interrupted_and_reconnect_restarts_it() {
    let mut rt = live();
    assert!(!shows(&rt, TITLE), "a live shell shows no overlay");

    rt.update_if(|s, _| {
        s.terminal_output(Output::Event(WebTerminalEventPayload::Exit {
            terminal_id: "pty-1".into(),
            exit_code: Some(1),
            signal: None,
        }));
        true
    });
    rt.frame(0.2);
    for line in [
        TITLE,
        BODY,
        "Terminal pane exception",
        "Critical error",
        "REF::pty-1",
    ] {
        assert!(shows(&rt, line), "the overlay shows {line:?}");
    }
    let before = spawns(&rt);
    let (x, y) = rt
        .find("terminal-reconnect-pty-1")
        .expect("the Reconnect Session button");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(RECONNECT))
    );
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.3);
    assert_eq!(
        spawns(&rt),
        before + 1,
        "Reconnect spawns a fresh shell for the tab"
    );
    assert_eq!(
        rt.state.terms.restarts.values().collect::<Vec<_>>(),
        ["pty-1"],
        "and it replaces pty-1"
    );
}

#[test]
fn the_reference_is_the_terminal_ids_first_eight_characters() {
    assert_eq!(
        ui::terminal::interrupted::reference("0123456789abcdef"),
        "REF::01234567"
    );
    assert_eq!(ui::terminal::interrupted::reference("pty-1"), "REF::pty-1");
}
