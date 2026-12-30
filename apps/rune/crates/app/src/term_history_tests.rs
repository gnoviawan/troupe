use super::*;

fn printed(cols: u16, rows: u16, bytes: &[u8]) -> Term {
    let mut term = Term::with_scrollback(cols, rows, 100);
    term.advance(bytes);
    term
}

fn lines(of: &[&str]) -> Vec<String> {
    of.iter().map(|l| (*l).to_owned()).collect()
}

/// Lines that left the screen count, a line that wrapped is one, and colours and blanks at the
/// end go.
#[test]
fn a_terminals_text_is_its_lines_without_the_width_of_the_pane() {
    let term = printed(6, 3, b"one\r\n\x1b[31mtwelve and more\x1b[0m\r\n\r\n$ ls   \r\n\r\n");
    assert_eq!(text_of(&term), Some(lines(&["one", "twelve and more", "", "$ ls"])));
    assert_eq!(text_of(&printed(6, 3, b"  \r\n")), None);
}

#[test]
fn a_full_screen_program_is_no_history() {
    let mut term = printed(20, 3, b"$ vim\r\n\x1b[?1049h~ ~ ~");
    assert_eq!(text_of(&term), Some(lines(&["$ vim"])), "what it covers is");
    term.advance(b"\x1b[?1049l");
    assert_eq!(text_of(&term), Some(lines(&["$ vim"])));
}

#[test]
fn saved_lines_come_back_as_they_were_in_a_pane_of_any_width() {
    let saved = lines(&["one", "twelve and more", "", "$ ls"]);
    for cols in [6, 80] {
        let mut term = Term::with_scrollback(cols, 3, 100);
        fill(&mut term, &saved);
        term.advance(b"$ new");
        let mut want = saved.clone();
        want.push("$ new".into());
        assert_eq!(text_of(&term), Some(want), "{cols} columns");
    }
}

/// A stored line is text: it can't switch the new shell's terminal to another mode, or make it
/// answer.
#[test]
fn a_saved_line_controls_nothing() {
    let mut term = Term::new(40, 5);
    fill(&mut term, &lines(&["a\x1b[?1049h\x1b[6nb\u{9b}2Jc"]));
    assert!(!term.alt_screen() && term.take_replies().is_empty());
    assert_eq!(text_of(&term), Some(lines(&["a[?1049h[6nb2Jc"])));
}

/// React saves what a program wrote while its terminal wasn't on screen.
#[test]
fn reacts_raw_output_becomes_text() {
    let raw = Printed::Raw("\x1b]0;title\x07\x1b[32mok\x1b[0m\r\nprogress 1\rprogress 2\r\n\x1b[?2004h$ ".into());
    assert_eq!(lines_of(raw), ["ok", "progress 2", "$"]);
}
