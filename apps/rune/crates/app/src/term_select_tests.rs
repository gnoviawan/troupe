use std::sync::{Arc, Mutex};

use troupe_term::Term;
use troupe_term::selection::{Selection, Unit};
use troupe_term::text::Point;

use super::{Find, Held, marks};
use crate::terminal::TermView;
use crate::tests::present;

fn palette() -> ui::terminal::Palette {
    ui::terminal::Palette::new(theme::tokens("troupe", true))
}

fn view(term: Term) -> TermView {
    TermView::new(Arc::new(Mutex::new(term)))
}

#[test]
fn a_selection_follows_scrolled_out_lines_and_clears_with_its_start() {
    let mut term = Term::with_scrollback(10, 2, 2);
    term.advance(b"a\r\nb\r\nc\r\nd");
    let sel = Selection { anchor: Point::new(1, 0), head: Point::new(2, 1), unit: Unit::Cell };
    let held = Held::new(sel, &term);
    term.advance(b"\r\ne");
    assert_eq!(held.current(&term).map(|s| s.anchor), Some(Point::new(0, 0)), "one line dropped");
    term.advance(b"\r\nf");
    assert_eq!(held.current(&term), None, "its first line is gone");
}

/// `clear` (`ED 2`, then `ED 3` for the saved lines) drops the scrollback a selection sat in.
/// xterm.js's `SelectionModel.handleTrim` only clears when the selection's *end* is trimmed and
/// otherwise clamps its start; a clear removes every saved row, so nothing stays highlighted on
/// the rows that take their place.
#[test]
fn a_clear_drops_a_selection_over_the_scrollback_it_removes() {
    let mut term = Term::with_scrollback(20, 3, 10);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    assert!(term.screen_start() > 0, "the print left saved lines");
    let sel = Selection { anchor: Point::new(0, 0), head: Point::new(1, 3), unit: Unit::Cell };
    let held = Held::new(sel, &term);
    term.advance(b"\x1b[H\x1b[2J\x1b[3J");
    assert_eq!(held.current(&term), None);
}

#[test]
fn marks_fill_the_selection_and_the_matches_on_visible_rows() {
    let mut term = Term::new(10, 3);
    term.advance(b"one two\r\nthree");
    let start = term.screen_start();
    let mut v = view(term);
    {
        let term = v.cells.lock().unwrap();
        v.selection = Some(Held::new(Selection { anchor: Point::new(start, 4), head: Point::new(start + 1, 2), unit: Unit::Cell }, &term));
    }
    v.find = Some(Find { matches: vec![troupe_term::search::Match { start: Point::new(start + 1, 0), end: Point::new(start + 1, 5) }], active: Some(0), ..Find::default() });
    let p = palette();
    let search = [rune::Color::BLACK, rune::Color::WHITE];
    let term = v.cells.lock().unwrap();
    let got: Vec<_> = marks(&v, &term, &p, search, true).iter().map(|m| (m.row, m.start, m.end, m.fill)).collect();
    assert_eq!(
        got,
        [(1, 0, 5, Some(rune::Color::WHITE)), (0, 4, 10, Some(p.selection)), (1, 0, 2, Some(p.selection))],
        "the active match, then the selection over two rows"
    );
}

#[test]
fn the_find_count_reads_like_a_find_widget() {
    let mut f = Find::default();
    assert_eq!(f.count(), "");
    f.edit = rune::TextEdit::new("x");
    assert_eq!(f.count(), "No results");
    f.matches = vec![troupe_term::search::Match { start: Point::new(0, 0), end: Point::new(0, 1) }; 3];
    f.active = Some(1);
    assert_eq!(f.count(), "2 of 3");
}

/// A state showing one terminal tab whose cells already hold `output`.
pub(crate) fn shown(output: &[u8]) -> rune::Runtime<crate::State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(client::ws::Output::Reply { call: 8, result: Ok(None) });
    s.apply(client::ws::Output::Reply { call: 9, result: Ok(None) });
    let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let mut term = Term::new(80, 24);
    term.advance(output);
    rt.update_if(move |s, _| {
        s.session.terms.views.insert("pty-1".into(), view(std::mem::replace(&mut term, Term::new(2, 1))));
        s.session.workspace.step(model::workspace::Event::AddTerminalTab("pty-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt
}

#[test]
fn a_drag_on_the_screen_selects_and_the_modifier_c_copies() {
    let mut rt = shown(b"hello world\r\nsecond line");
    let (cx, cy) = rt.find("terminal-pty-1").expect("the terminal screen");
    let m = rt.state.session.terms.metrics();
    let rows = 24.0;
    let (x0, y0) = (cx - 40.0 * m.cell_w, cy - rows / 2.0 * m.cell_h);
    rt.pointer_down(x0 + 1.0, y0 + m.cell_h / 2.0);
    rt.pointer_move(x0 + 3.0 * m.cell_w, y0 + m.cell_h * 1.2);
    rt.pointer_move(x0 + 6.0 * m.cell_w + 1.0, y0 + m.cell_h * 1.5);
    rt.pointer_up(x0 + 6.0 * m.cell_w + 1.0, y0 + m.cell_h * 1.5);
    rt.frame(0.048);
    let selected = |rt: &rune::Runtime<crate::State>| {
        let view = &rt.state.session.terms.views["pty-1"];
        let term = view.cells.lock().unwrap();
        view.selection.and_then(|h| h.current(&term)).map(|s| s.text(term.lines()))
    };
    assert_eq!(selected(&rt).as_deref(), Some("hello world\nsecond"));
    // ⌘C on macOS and Ctrl+C elsewhere, as a window sends them: it copies and keeps the selection.
    let mac = cfg!(target_os = "macos");
    let mods = rune::Mods { cmd: true, ctrl: !mac, logo: mac, ..rune::Mods::default() };
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods });
    rt.frame(0.064);
    assert_eq!(selected(&rt).as_deref(), Some("hello world\nsecond"), "a copy is not input");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("hello world\nsecond"));
}

fn click_url(rt: &mut rune::Runtime<crate::State>, x: f32, y: f32, mods: Option<rune::Mods>) {
    if let Some(mods) = mods {
        rt.physical_input(rune::PhysicalInput::Modifiers(mods));
        rt.frame(0.0);
    }
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.064);
    // Past the double-click interval, so the next press is a new click.
    rt.frame(1.0);
}

#[test]
fn a_terminal_url_opens_on_ctrl_or_cmd_click_and_not_on_a_plain_click() {
    let mut rt = shown(b"see https://example.com/a ok");
    let (cx, cy) = rt.find("terminal-pty-1").expect("the terminal screen");
    let m = rt.state.session.terms.metrics();
    let (x, y) = (cx - 40.0 * m.cell_w + 8.5 * m.cell_w, cy - 12.0 * m.cell_h + m.cell_h / 2.0);
    rt.pointer_move(x, y);
    rt.frame(0.048);
    assert!(rt.state.session.terms.views["pty-1"].hover.is_some(), "the link under the pointer is underlined");
    click_url(&mut rt, x, y, None);
    assert!(rt.state.session.chat.link_confirm.is_none());
    assert!(rt.take_url_requests().is_empty(), "a plain click does not open the link");
    click_url(&mut rt, x, y, Some(rune::Mods { ctrl: true, ..rune::Mods::default() }));
    assert!(rt.state.session.chat.link_confirm.is_none(), "Ctrl+click does not ask first");
    assert_eq!(rt.take_url_requests(), vec!["https://example.com/a".to_owned()]);
    click_url(&mut rt, x, y, Some(rune::Mods { cmd: true, ..rune::Mods::default() }));
    assert_eq!(rt.take_url_requests(), vec!["https://example.com/a".to_owned()], "Cmd+click opens it too");
}

#[test]
fn terminal_search_opens_a_find_bar_that_counts_and_escape_closes() {
    let mut rt = shown(b"needle one\r\ntwo needle\r\nneedle three");
    let (cx, cy) = rt.find("terminal-pty-1").expect("the terminal screen");
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(0.048);
    rt.update_if(|s, tx| {
        s.fire("terminalSearch", tx);
        true
    });
    rt.frame(0.064);
    assert!(present(&rt, "terminal-find-bar-pty-1"), "the find bar opened");
    for c in "needle".chars() {
        rt.key(rune::KeyEvent { key: rune::Key::Text(c.to_string()), mods: rune::Mods::default() });
    }
    rt.frame(0.08);
    // The app's poll reads the matches; this runtime has no poll.
    rt.update_if(|s, _| s.pump_terminals(0.1));
    rt.frame(0.1);
    let find = rt.state.session.terms.views["pty-1"].find.clone().expect("open");
    assert_eq!((find.matches.len(), find.count()), (3, "1 of 3".to_owned()), "the first match in view is active");
    // The field's first Escape blurs it; the app's key handler (not in this runtime) takes the
    // next one.
    let escape = rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
    rt.key(escape.clone());
    rt.frame(0.12);
    rt.update_if(move |s, tx| crate::keys::on_key(s, &escape, tx));
    rt.frame(0.14);
    assert!(rt.state.session.terms.views["pty-1"].find.is_none(), "Escape closed the find bar");
}

#[test]
fn output_under_an_open_find_bar_is_searched_again_once_it_settles() {
    let mut s = crate::State::default();
    let mut term = Term::new(20, 5);
    term.advance(b"needle\r\n");
    s.session.terms.views.insert("pty-1".into(), view(term));
    s.session.terms.views.get_mut("pty-1").unwrap().find = Some(Find { edit: rune::TextEdit::new("needle"), ..Find::default() });
    assert!(s.refresh_terminal_finds(&[], 1.0), "a new query is searched at once");
    let count = |s: &crate::State| s.session.terms.views["pty-1"].find.as_ref().unwrap().matches.len();
    assert_eq!(count(&s), 1);
    s.session.terms.views["pty-1"].cells.lock().unwrap().advance(b"needle\r\n");
    let changed = ["pty-1".to_owned()];
    assert!(!s.refresh_terminal_finds(&changed, 2.0), "output does not rescan at once");
    s.session.terms.views["pty-1"].cells.lock().unwrap().advance(b"needle\r\n");
    assert!(!s.refresh_terminal_finds(&changed, 2.15), "more output waits again");
    assert_eq!(s.next_find_refresh(), Some(2.15 + 0.2));
    assert!(!s.refresh_terminal_finds(&[], 2.3));
    assert!(s.refresh_terminal_finds(&[], 2.36), "200 ms after the last output it reads again");
    assert_eq!((count(&s), s.next_find_refresh()), (3, None));
}

#[test]
fn a_new_width_drops_the_selection_and_searches_again() {
    let mut s = crate::State::default();
    let mut term = Term::new(80, 5);
    term.advance(b"some words and then a needle\r\n$");
    s.session.terms.views.insert("pty-1".into(), view(term));
    s.terminal_select_all("pty-1");
    s.session.terms.views.get_mut("pty-1").unwrap().find = Some(Find { edit: rune::TextEdit::new("needle"), ..Find::default() });
    s.refresh_terminal_finds(&[], 1.0);
    let found = |s: &crate::State| s.session.terms.views["pty-1"].find.as_ref().unwrap().matches[0].start;
    assert_eq!(found(&s).line, 0);
    s.session.terms.sessions.spawn(1, "p-a", None);
    let pty = model::terminal::Spawned { id: "pty-1".into(), shell: "bash".into(), cwd: "/a".into(), pid: 1, cols: 80, rows: 5, claim: "claim".into() };
    s.session.terms.sessions.spawned(1, pty);
    let (width, height) = (10.0 * s.session.terms.metrics().cell_w + 40.0, 200.0);
    s.terminal_measured("pty-1", width, height, &mut rune::Tx::default());
    assert!(s.session.terms.views["pty-1"].selection.is_none());
    assert!(s.refresh_terminal_finds(&[], 1.1));
    assert!(found(&s).line > 0, "the needle is on a later line now");
}

/// Lines that came in since the view was last held don't count twice after Find went to a match.
#[test]
fn finds_next_match_stays_on_screen_with_output_pending() {
    let mut s = crate::tests::showing_alpha();
    let cells = std::sync::Arc::new(std::sync::Mutex::new(Term::with_scrollback(40, 5, 500)));
    let print = |from: usize, to: usize| {
        let mut term = cells.lock().unwrap();
        for n in from..to {
            term.advance(format!("{} {n}\r\n", if n == 20 { "needle" } else { "line" }).as_bytes());
        }
    };
    print(0, 100);
    let mut view = TermView::new(cells.clone());
    view.hold_lines();
    view.scrolled = 10;
    view.find = Some(Find { edit: rune::TextEdit::new("needle"), ..Find::default() });
    s.session.terms.views.insert("pty-1".into(), view);
    s.refresh_terminal_finds(&[], 1.0);
    assert_eq!(s.session.terms.views["pty-1"].find.as_ref().expect("the bar").matches.len(), 1);
    s.session.terms.views.get_mut("pty-1").expect("a view").scrolled = 10;
    print(100, 108);
    s.terminal_find_step("pty-1", false);
    s.session.terms.views.get_mut("pty-1").expect("a view").hold_lines();
    let term = cells.lock().unwrap();
    let top = term.screen_start() - s.session.terms.views["pty-1"].scrolled;
    assert!((top..top + 5).contains(&20), "the match is at line 20, the screen starts at {top}");
}
