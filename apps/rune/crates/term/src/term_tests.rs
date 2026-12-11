use crate::{Color, Flags, Term};

fn text(term: &Term, row: usize) -> String {
    term.screen_line(row).map(|l| l.cells.iter().map(|c| if c.ch == '\0' { ' ' } else { c.ch }).collect::<String>()).unwrap_or_default().trim_end().to_owned()
}

#[test]
fn prints_wraps_and_scrolls_into_scrollback() {
    let mut t = Term::with_scrollback(4, 2, 10);
    t.advance(b"abcdef\r\ngh\r\nij");
    assert_eq!(text(&t, 0), "gh");
    assert_eq!(text(&t, 1), "ij");
    assert_eq!(t.lines().len(), 4);
    assert!(t.lines()[1].wrapped, "ef continues abcd");
    assert_eq!(t.cursor().col, 2);
}

#[test]
fn sgr_sets_colours_and_flags() {
    let mut t = Term::new(10, 2);
    t.advance(b"\x1b[1;9;38;5;208;48;2;1;2;3mX");
    let c = &t.screen_line(0).unwrap().cells[0];
    assert_eq!(c.style.fg, Color::Indexed(208));
    assert_eq!(c.style.bg, Color::Rgb(1, 2, 3));
    assert!(c.style.flags.contains(Flags::BOLD) && c.style.flags.contains(Flags::STRIKE));
}

#[test]
fn wide_characters_take_two_cells() {
    let mut t = Term::new(10, 2);
    t.advance("中x".as_bytes());
    let cells = &t.screen_line(0).unwrap().cells;
    assert_eq!((cells[0].ch, cells[0].width), ('中', 2));
    assert_eq!(cells[1].width, 0);
    assert_eq!(cells[2].ch, 'x');
}

#[test]
fn the_alternate_screen_keeps_the_normal_one() {
    let mut t = Term::new(10, 3);
    t.advance(b"shell\x1b[?1049h\x1b[2Jvim");
    assert!(t.alt_screen());
    assert_eq!(text(&t, 0), "     vim");
    t.advance(b"\x1b[?1049l");
    assert_eq!(text(&t, 0), "shell");
}

#[test]
fn answers_cursor_reports() {
    let mut t = Term::new(10, 3);
    t.advance(b"ab\x1b[6n\x1b[c");
    assert_eq!(t.take_replies(), b"\x1b[1;3R\x1b[?1;2c");
}

#[test]
fn a_reset_keeps_the_answers_owed_before_it() {
    let mut t = Term::new(10, 3);
    t.advance(b"ab\x1b[6n\x1bc");
    assert_eq!(t.take_replies(), b"\x1b[1;3R");
    assert_eq!(text(&t, 0), "");
}

#[test]
fn reverse_wrap_backspace_changes_the_unwrapped_line() {
    let mut t = Term::new(4, 3);
    t.advance(b"abcdef\x1b[?45h");
    let before = t.screen_line(1).map(|l| l.rev);
    t.advance(b"\r\x08");
    let line = t.screen_line(1).expect("row 1");
    assert!(!line.wrapped);
    assert_ne!(Some(line.rev), before, "a line whose wrap flag cleared has a new revision");
}

#[test]
fn a_mark_after_a_resize_to_two_columns_does_not_underflow() {
    // A lone variation selector leaves a zero-width cell at column 0; the resize puts the
    // cursor on column 1 right after it, where a mark used to reach for column -1.
    let mut t = Term::new(4, 2);
    t.advance("\u{fe0f}a".as_bytes());
    t.resize(2, 2);
    t.advance("\u{301}".as_bytes());
    assert_eq!(t.cursor().col, 2);
    assert_eq!(text(&t, 0), "\u{fe0f}\u{301}");
}

#[test]
fn a_cell_keeps_a_bounded_run_of_marks() {
    let mut t = Term::new(10, 2);
    let mut bytes = b"e".to_vec();
    bytes.extend("\u{301}".repeat(100).as_bytes());
    t.advance(&bytes);
    let cell = &t.screen_line(0).unwrap().cells[0];
    assert_eq!(cell.marks.as_deref().map(|m| m.chars().count()), Some(crate::cell::MAX_MARKS));
    assert_eq!(t.cursor().col, 1);
}

/// Parse time for `n` marks on one cell, the best of three runs.
fn mark_run_secs(n: usize) -> f64 {
    let mut bytes = b"e".to_vec();
    bytes.extend("\u{301}".repeat(n).as_bytes());
    (0..3)
        .map(|_| {
            let mut t = Term::new(80, 24);
            let start = std::time::Instant::now();
            t.advance(&bytes);
            start.elapsed().as_secs_f64()
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_million_marks_parse_in_linear_time() {
    let small = mark_run_secs(100_000);
    let big = mark_run_secs(1_000_000);
    // Linear time reads about 10x; the quadratic append read over 1000x.
    assert!(big < small * 40.0, "100k marks {small:.3}s, 1M marks {big:.3}s");
}

#[test]
fn dropped_counts_lines_the_scrollback_lets_go() {
    let mut t = Term::with_scrollback(4, 2, 3);
    t.advance(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7");
    assert_eq!(t.lines().len(), 5);
    assert_eq!(t.dropped(), 2);
}

/// `ED 3`, which `clear` sends after `ED 2`, trims the saved lines: xterm.js's `trimStart` counts
/// them, so a position taken earlier (a selection, the prompt mark) moves up with the rows that
/// stayed instead of highlighting the ones that took their place.
#[test]
fn erase_saved_lines_drops_the_scrollback_it_removes() {
    let mut t = Term::with_scrollback(20, 3, 10);
    t.advance(b"one\r\ntwo\r\nthree\r\nfour\r\nfive");
    let saved = t.screen_start();
    let before = t.dropped();
    assert!(saved > 0, "the print left saved lines");
    t.advance(b"\x1b[3J");
    assert_eq!(t.dropped(), before + saved, "every saved line counts as dropped");
    assert_eq!(t.screen_start(), 0);
}

#[test]
fn a_million_marks_after_a_resize_to_two_columns_stay_bounded() {
    // Both R7a findings at once: the mark run lands right after the 2-column resize.
    let marks = "\u{301}".repeat(1_000_000);
    let mut t = Term::new(4, 2);
    t.advance("\u{fe0f}a".as_bytes());
    t.resize(2, 2);
    t.advance(marks.as_bytes());
    t.resize(2, 2);
    t.advance(marks.as_bytes());
    assert!(t.cursor().col <= 2, "the cursor stays on the screen or its pending wrap");
    for row in 0..2 {
        for cell in &t.screen_line(row).expect("a row").cells {
            let kept = cell.marks.as_deref().map_or(0, |m| m.chars().count());
            assert!(kept <= crate::cell::MAX_MARKS, "a cell kept {kept} marks");
        }
    }
}

#[test]
fn a_mark_with_no_base_at_the_wrap_point_wraps_on_the_next_print() {
    // `printf 'ab\r\033[2Ć́X'` on 2 columns, as xterm.js runs it: the cursor stops
    // on column 1, the first mark takes that cell, and the second has no base cell at the wrap
    // point. X then wraps to the next row: it fills column 0, and the cursor rests on column 1.
    let mut t = Term::new(2, 3);
    t.advance("ab\r\x1b[2C\u{301}\u{301}".as_bytes());
    assert_eq!((t.cursor().row, t.cursor().col), (0, 2), "the cursor never passes the edge");
    t.advance(b"X");
    assert_eq!(text(&t, 1), "X");
    assert_eq!((t.cursor().row, t.cursor().col), (1, 1));
    assert!(t.screen_line(1).expect("a row").wrapped, "the row continues the one above");
}

#[test]
fn a_third_mark_at_the_wrap_point_carries_on_at_column_zero_and_scrolls_at_the_bottom() {
    let mut t = Term::new(2, 1);
    t.advance("ab\r\x1b[2C\u{301}\u{301}\u{301}".as_bytes());
    assert_eq!((t.cursor().row, t.cursor().col), (0, 1), "the bottom row scrolled, the mark took column 0");
    let cell = &t.screen_line(0).expect("a row").cells[0];
    assert_eq!(cell.ch, '\u{301}');
}

#[test]
fn a_line_feed_after_a_mark_at_the_wrap_point_keeps_the_wrap_point() {
    // xterm.js steps the cursor from `cols + 1` back to `cols`, so the next character wraps.
    let mut t = Term::new(2, 3);
    t.advance("ab\r\x1b[2C\u{301}\u{301}\n".as_bytes());
    assert_eq!((t.cursor().row, t.cursor().col), (1, 2));
    t.advance(b"Y");
    assert_eq!((t.cursor().row, t.cursor().col), (2, 1));
    assert_eq!(text(&t, 2), "Y");
}

#[test]
fn an_erase_after_a_mark_at_the_wrap_point_clamps_like_xterm() {
    // CSI K restricts the cursor to `cols`, so the line feed then steps back to `cols - 1`.
    let mut t = Term::new(2, 3);
    t.advance("ab\r\x1b[2C\u{301}\u{301}\x1b[K\nY".as_bytes());
    assert_eq!(text(&t, 1), " Y");
    assert_eq!((t.cursor().row, t.cursor().col), (1, 2));
}
