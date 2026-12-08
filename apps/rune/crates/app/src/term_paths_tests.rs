use troupe_term::Term;
use troupe_term::text::Point;

use super::{OPEN_FAILED, path_at};

fn screen(output: &[u8]) -> Term {
    let mut term = Term::new(80, 4);
    term.advance(output);
    term
}

fn url_at(term: &Term, col: usize) -> Option<String> {
    path_at(term.lines(), Point::new(term.screen_start(), col)).map(|l| l.url)
}

/// `buildTerminalPathLinks` (`lib/file-path-links.ts`): a path with a line suffix, an
/// explicit prefix or a lettered extension links; prose and URLs do not.
#[test]
fn paths_in_output_link_and_urls_and_prose_do_not() {
    let term = screen(b"error at src/main.rs:12:4 here");
    assert_eq!(url_at(&term, 12).as_deref(), Some("src/main.rs:12:4"));
    assert_eq!(url_at(&term, 2), None, "plain words are not a path");
    let term = screen(b"see ./notes/todo and 2.5/3.0 ok");
    assert_eq!(url_at(&term, 6).as_deref(), Some("./notes/todo"));
    assert_eq!(url_at(&term, 22), None, "a ratio is not a path");
    let term = screen(b"open https://example.com/a/b.rs now");
    assert_eq!(url_at(&term, 10), None, "a URL is a web link, not a file");
}

/// A terminal runtime with live session `pty-1` in folder `/a` of project `p-a`.
fn shown(output: &[u8]) -> rune::Runtime<crate::State> {
    let mut rt = crate::term_select::tests::shown(output);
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
    rt.frame(0.06);
    rt
}

/// Clicks cell `col` of the screen's first row at time `at`, holding `mods`.
fn click(rt: &mut rune::Runtime<crate::State>, at: f64, col: f32, mods: rune::Mods) {
    let screen = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("terminal-pty-1"))
        .expect("the terminal screen")
        .rect;
    let m = rt.state.terms.metrics();
    let (x, y) = (
        screen[0] + (col + 0.5) * m.cell_w,
        screen[1] + m.cell_h / 2.0,
    );
    rt.physical_input(rune::PhysicalInput::Modifiers(mods));
    rt.pointer_move(x, y);
    rt.frame(at);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(at + 0.02);
    rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::default()));
}

fn toasts(rt: &rune::Runtime<crate::State>) -> Vec<String> {
    rt.state
        .toasts
        .visible()
        .iter()
        .map(|t| t.title.clone())
        .collect()
}

/// React `ConnectedTerminal.tsx:692-734`: a plain click on a path does nothing, Cmd/Ctrl+click
/// opens it, and a path outside the terminal's folder and project gets "File not found".
#[test]
fn cmd_or_ctrl_click_on_a_path_opens_it_and_a_plain_click_does_not() {
    let mut rt = shown(b"see src/lib.rs and /etc/hosts.txt here");
    click(&mut rt, 1.0, 6.0, rune::Mods::default());
    assert!(toasts(&rt).is_empty(), "a plain click opens nothing");
    assert!(
        rt.state.terms.views["pty-1"].hover.is_some(),
        "the path under the pointer is underlined"
    );

    click(
        &mut rt,
        2.0,
        6.0,
        rune::Mods {
            cmd: true,
            ctrl: true,
            ..rune::Mods::default()
        },
    );
    // The test has no server: a path that got as far as asking the host says so.
    assert_eq!(
        toasts(&rt),
        [OPEN_FAILED],
        "src/lib.rs under /a is looked up on the host"
    );

    rt.state.toasts = Default::default();
    click(
        &mut rt,
        3.0,
        22.0,
        rune::Mods {
            ctrl: true,
            ..rune::Mods::default()
        },
    );
    assert_eq!(
        toasts(&rt),
        ["File not found: /etc/hosts.txt"],
        "outside the terminal's folders: refused"
    );
}
