//! Property tests for what a new width does to the lines of a terminal, from #3759 (#3012).

use proptest::prelude::*;

use crate::Term;
use crate::cell::Line;

/// The text of each line as the program wrote it, without the blanks at its end and without the
/// blank lines at the end of all. A blank cell that a wide character left behind is no text.
fn written(term: &Term) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    let lines: Vec<&Line> = term.lines().iter().collect();
    for (at, line) in lines.iter().enumerate() {
        if !line.wrapped || texts.is_empty() {
            texts.push(String::new());
        }
        let goes_on = lines.get(at + 1).is_some_and(|next| next.wrapped);
        let text: String = line.cells.iter().filter(|cell| cell.width > 0).map(|cell| if cell.has_content() { cell.text() } else { " ".into() }).collect();
        let last = line.cells.last().is_some_and(|cell| !cell.has_content() && cell.width == 1);
        let text = if goes_on && last { &text[..text.len() - 1] } else { &text[..] };
        texts.last_mut().expect("a line").push_str(text);
    }
    let mut texts: Vec<String> = texts.iter().map(|text| text.trim_end().to_owned()).collect();
    while texts.last().is_some_and(String::is_empty) {
        texts.pop();
    }
    texts
}

fn a_line() -> impl Strategy<Value = String> {
    let word = prop::sample::select(vec!["a", "bc", "def", "0123456789", "中", "文字", "🚀", "e\u{301}", " ", "  x"]);
    prop::collection::vec(word, 0..12).prop_map(|words| words.concat())
}

fn sizes() -> impl Strategy<Value = Vec<(u16, u16)>> {
    prop::collection::vec((2u16..40, 1u16..8), 1..6)
}

/// A terminal with `lines`, and the prompt of a shell below them.
fn terminal(lines: &[String], cols: u16, rows: u16, scrollback: usize) -> Term {
    let mut term = Term::with_scrollback(cols, rows, scrollback);
    for line in lines {
        term.advance(format!("{line}\r\n").as_bytes());
    }
    term.advance(b"$");
    term
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    /// Whatever sizes a terminal gets, all its text stays, line for line, and the cursor stays
    /// behind the prompt. Back at its first size it is as it was.
    #[test]
    fn a_new_size_loses_no_text(lines in prop::collection::vec(a_line(), 0..12), first in (2u16..40, 1u16..8), sizes in sizes()) {
        let mut term = terminal(&lines, first.0, first.1, 1000);
        let before = written(&term);
        for (cols, rows) in sizes.into_iter().chain([first]) {
            term.resize(cols, rows);
            prop_assert_eq!(written(&term), &before[..], "{}x{}", cols, rows);
            let (at, cursor) = (term.screen_start(), term.cursor());
            prop_assert_eq!(term.lines()[at + cursor.row].cells[0].ch, '$');
            prop_assert!(term.lines().iter().all(|line| line.cells.len() == usize::from(cols)));
            prop_assert!(cursor.row < usize::from(rows));
        }
    }

    /// Lines wrap at a new width as they would have, had the terminal had it from the start.
    #[test]
    fn a_new_width_wraps_as_a_new_terminal_does(lines in prop::collection::vec(a_line(), 0..12), (from, to) in (2u16..40, 2u16..40), rows in 1u16..8) {
        // A terminal that prints blanks up to its edge keeps them on a line of their own.
        let lines: Vec<String> = lines.iter().map(|line| line.trim_end().to_owned()).collect();
        let mut term = terminal(&lines, from, rows, 1000);
        term.resize(to, rows);
        let new = terminal(&lines, to, rows, 1000);
        let shape = |term: &Term| term.lines().iter().map(|line| (line.wrapped, line.cells.iter().map(crate::Cell::text).collect::<String>())).collect::<Vec<_>>();
        prop_assert_eq!(shape(&term), shape(&new));
    }

    /// With text below the cursor, as a menu of the shell, the cursor stays on its line, and all
    /// text up to there stays.
    #[test]
    fn the_cursor_stays_on_its_line(above in prop::collection::vec(a_line(), 0..8), below in prop::collection::vec(a_line(), 0..6), cols in 2u16..40, widths in prop::collection::vec(2u16..40, 1..6), rows in 2u16..12) {
        let mut term = terminal(&above, cols, rows, 1000);
        term.advance(b"\x1b7");
        for line in &below {
            term.advance(format!("\r\n{line}").as_bytes());
        }
        term.advance(b"\x1b8");
        let at_prompt = |term: &Term| term.lines()[term.screen_start() + term.cursor().row].cells[0].ch == '$';
        // Text that scrolled the prompt away leaves nothing to check.
        if !at_prompt(&term) {
            return Ok(());
        }
        let end = |term: &Term| written(term).iter().position(|text| text == "$");
        let before = written(&term);
        for width in widths {
            term.resize(width, rows);
            prop_assert!(at_prompt(&term), "the cursor is at {:?}", term.cursor());
            let prompt = end(&term).expect("the prompt");
            prop_assert_eq!(&written(&term)[..=prompt], &before[..=prompt]);
        }
        // The saved cursor moved along with that line.
        term.advance(b"\x1b[H\x1b8");
        prop_assert!(at_prompt(&term), "the saved cursor is at {:?}", term.cursor());
    }

    /// A buffer that is full drops its first lines, as output does, and keeps the last ones.
    #[test]
    fn a_full_buffer_keeps_its_end(lines in prop::collection::vec(a_line(), 0..12), (from, to) in (2u16..40, 2u16..40), rows in 1u16..8, scrollback in 0usize..6) {
        let mut term = terminal(&lines, from, rows, scrollback);
        let mut roomy = terminal(&lines, from, rows, 1000);
        let kept = term.lines().len();
        let missing = roomy.lines().len() - kept;
        let dropped = term.dropped();
        term.resize(to, rows);
        roomy.resize(to, rows);
        prop_assert!(term.lines().len() <= usize::from(rows) + scrollback);
        prop_assert!(term.dropped() >= dropped);
        if missing == 0 {
            let cells = |term: &Term| term.lines().iter().rev().take(term.rows()).map(|line| line.cells.clone()).collect::<Vec<_>>();
            prop_assert_eq!(cells(&term), cells(&roomy));
            prop_assert_eq!(term.dropped() - dropped, roomy.lines().len() - term.lines().len());
        }
    }
}

fn text(term: &Term) -> Vec<String> {
    term.lines().iter().map(|line| line.cells.iter().map(crate::Cell::text).collect()).collect()
}

#[test]
fn the_saved_cursor_stays_at_its_character() {
    let widths = [2, 3, 20, 4];
    for (at, ch) in "abcdefgh".chars().enumerate() {
        for steps in 1..=widths.len() {
            let mut term = Term::new(4, 8);
            term.advance(format!("abcdefgh\x1b[{};{}H\x1b7\x1b[3;1H$", at / 4 + 1, at % 4 + 1).as_bytes());
            for &cols in &widths[..steps] {
                term.resize(cols, 8);
            }
            term.advance(b"\x1b8");
            let (row, col) = (term.screen_start() + term.cursor().row, term.cursor().col);
            assert_eq!(term.lines()[row].cells[col].ch, ch, "after {:?}", &widths[..steps]);
        }
    }
}

#[test]
fn a_prompt_that_left_the_scrollback_gets_no_status() {
    let mut term = Term::with_scrollback(6, 2, 0);
    term.advance(b"\x1b]133;A;termul\x07$ cmd\r\none\r\ntwo");
    term.resize(5, 2);
    term.advance(b"\x1b]133;D;2;termul\x07");
    assert!(term.lines().iter().all(|line| line.status.is_none()), "{:?}", text(&term));
}

#[test]
fn a_command_gets_its_status_after_its_prompt_moved() {
    let mut term = Term::new(10, 4);
    term.advance(b"a long line of output\r\n\x1b]133;A;termul\x07$ make\r\nand more of it");
    term.resize(5, 4);
    term.advance(b"\r\n\x1b]133;D;2;termul\x07");
    let of: Vec<(usize, Option<i64>)> = term.lines().iter().enumerate().filter(|(_, line)| line.status.is_some()).map(|(at, line)| (at, line.status)).collect();
    assert_eq!(of, [(5, Some(2))], "{:?}", text(&term));
    assert_eq!(text(&term)[5], "$ mak");
}

#[test]
fn a_line_that_a_join_leaves_blank_goes() {
    // "abcdefghi" on three lines, and then all but "abc" is erased.
    let mut term = Term::new(3, 5);
    term.advance(b"abcdefghi\r\n$\x1b[2;1H\x1b[3X\x1b[3;1H\x1b[3X\x1b[4;2H");
    term.resize(4, 5);
    assert_eq!(text(&term)[..2], ["abc", "$"]);
}

/// A drag of a pane's edge resizes at each step, with the whole scrollback there.
#[test]
fn a_full_scrollback_wraps_again_at_once() {
    let mut term = Term::with_scrollback(120, 40, 50_000);
    for _ in 0..50_000 {
        term.advance(b"a line of output that is longer than one half of the terminal is wide, so it wraps\r\n");
    }
    let started = std::time::Instant::now();
    term.resize(60, 40);
    term.resize(120, 40);
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
}
