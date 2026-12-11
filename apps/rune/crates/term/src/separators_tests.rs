use crate::Term;

const A: &str = "\x1b]133;A;termul\x07";

/// The trimmed text of each line that carries a separator.
fn separated(t: &Term) -> Vec<String> {
    t.lines()
        .iter()
        .filter(|l| l.separator)
        .map(|l| l.cells.iter().map(crate::Cell::text).collect::<String>().trim().to_owned())
        .collect()
}

fn term(bytes: &str) -> Term {
    let mut t = Term::new(40, 10);
    t.advance(bytes.as_bytes());
    t
}

/// `command-separators.ts:65-140`: the host's spacer leaves a blank row above Troupe's prompt
/// mark, and output above it, so the prompt row gets a line along its top.
#[test]
fn a_spaced_prompt_mark_after_output_draws_a_separator_on_its_row() {
    let t = term(&format!("{A}$ ls\r\nfile\r\n\r\n{A}$ "));
    assert_eq!(separated(&t), ["$"], "the second prompt is separated, the first has nothing above it");
}

#[test]
fn no_separator_without_the_spacer_row_or_output_above_or_on_the_alternate_screen() {
    assert!(separated(&term(&format!("out\r\n{A}$ "))).is_empty(), "no blank row above the mark");
    assert!(separated(&term(&format!("\r\n\r\n{A}$ "))).is_empty(), "nothing but blank rows above");
    assert!(separated(&term("out\r\n\r\n\x1b]133;A\x07$ ")).is_empty(), "a plain 133;A is a user prompt's");
    assert!(separated(&term(&format!("out\r\n\r\n\x1b[?1049h{A}$ "))).is_empty(), "the alternate screen has none");
}

#[test]
fn a_second_mark_on_the_same_row_draws_one_separator() {
    let t = term(&format!("out\r\n\r\n{A}{A}$ "));
    assert_eq!(separated(&t), ["$"]);
}

/// `ED 2` (erase all) resets every screen row, and xterm.js's `_resetBufferLine` clears that
/// row's markers: a `clear` leaves no dividers on the rows it erased.
#[test]
fn erase_all_drops_the_separators_on_the_screen() {
    let mut t = term(&format!("a\r\n\r\n{A}$ one\r\nb\r\n\r\n{A}$ two"));
    assert_eq!(separated(&t), ["$ one", "$ two"]);
    t.advance(b"\x1b[H\x1b[2J");
    assert!(separated(&t).is_empty());
}

/// `ED 1` (erase above) resets the rows above the cursor and keeps the row under it, so only
/// the dividers above go.
#[test]
fn erase_above_drops_the_separators_above_the_cursor_row() {
    let mut t = term(&format!("a\r\n\r\n{A}$ one\r\nb\r\n\r\n{A}$ two"));
    assert_eq!(separated(&t), ["$ one", "$ two"]);
    t.advance(b"\x1b[5;1H\x1b[1J");
    assert_eq!(separated(&t), ["$ two"]);
}

/// `ED 0` (erase below) on the normal screen drops the separators at and below the cursor row,
/// as React disposes their markers; rows above keep theirs.
#[test]
fn erase_below_drops_separators_from_the_cursor_row_down() {
    let mut t = term(&format!("a\r\n\r\n{A}$ one\r\nb\r\n\r\n{A}$ two"));
    assert_eq!(separated(&t), ["$ one", "$ two"]);
    t.advance(b"\x1b[3;1H\x1b[J");
    assert!(separated(&t).is_empty(), "the clear from row 3 dropped both");
    let mut t = term(&format!("a\r\n\r\n{A}$ one\r\nb\r\n\r\n{A}$ two"));
    t.advance(b"\x1b[4;1H\x1b[J");
    assert_eq!(separated(&t), ["$ one"], "a row above the cursor keeps its line");
}
