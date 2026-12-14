//! Move, copy, delete and select line, and the matching bracket, against CodeMirror 6.10's
//! `commands.ts` behaviour.

use crate::matching::Lex;
use crate::{Command, Editor, Selection};

fn at(text: &str, anchor: usize, head: usize) -> Editor {
    let mut ed = Editor::new(text);
    ed.apply(Command::Select(Selection { anchor, head }), 0.0);
    ed
}

fn sel(ed: &Editor) -> (usize, usize) {
    let s = ed.selection();
    (s.anchor, s.head)
}

#[test]
fn move_line_down_swaps_with_the_next_line_and_the_caret_follows() {
    let mut ed = at("one\ntwo\nthree", 5, 5);
    assert!(ed.apply(Command::MoveLines { down: true }, 1.0));
    assert_eq!(ed.text(), "one\nthree\ntwo");
    assert_eq!(sel(&ed), (11, 11));
}

#[test]
fn move_lines_up_takes_every_selected_line_and_keeps_the_selection() {
    let mut ed = at("a\nb\nc\nd", 2, 5);
    ed.apply(Command::MoveLines { down: false }, 1.0);
    assert_eq!(ed.text(), "b\nc\na\nd");
    assert_eq!(sel(&ed), (0, 3));
}

#[test]
fn move_lines_stops_at_the_first_and_last_line() {
    let mut ed = at("a\nb", 0, 0);
    assert!(!ed.apply(Command::MoveLines { down: false }, 1.0));
    let mut ed = at("a\nb", 3, 3);
    assert!(!ed.apply(Command::MoveLines { down: true }, 1.0));
    assert_eq!(ed.text(), "a\nb");
}

#[test]
fn a_selection_ending_at_a_line_start_leaves_that_line_out_of_the_block() {
    let mut ed = at("a\nb\nc", 0, 4);
    ed.apply(Command::MoveLines { down: true }, 1.0);
    assert_eq!(ed.text(), "c\na\nb");
}

#[test]
fn move_lines_is_one_undo_step() {
    let mut ed = at("a\nb\nc", 2, 2);
    ed.apply(Command::MoveLines { down: true }, 1.0);
    ed.apply(Command::Undo, 2.0);
    assert_eq!(ed.text(), "a\nb\nc");
    assert_eq!(sel(&ed), (2, 2));
}

#[test]
fn copy_line_up_keeps_the_selection_on_the_top_copy() {
    let mut ed = at("a\nbc\nd", 3, 3);
    ed.apply(Command::CopyLines { down: false }, 1.0);
    assert_eq!(ed.text(), "a\nbc\nbc\nd");
    assert_eq!(sel(&ed), (3, 3));
}

#[test]
fn copy_line_down_puts_the_selection_on_the_bottom_copy() {
    let mut ed = at("a\nbc\nd", 2, 4);
    ed.apply(Command::CopyLines { down: true }, 1.0);
    assert_eq!(ed.text(), "a\nbc\nbc\nd");
    assert_eq!(sel(&ed), (5, 7));
}

#[test]
fn copy_lines_copies_a_multi_line_block_and_undoes_in_one_step() {
    let mut ed = at("a\nb\nc", 0, 3);
    ed.apply(Command::CopyLines { down: true }, 1.0);
    assert_eq!(ed.text(), "a\nb\na\nb\nc");
    ed.apply(Command::Undo, 2.0);
    assert_eq!(ed.text(), "a\nb\nc");
}

#[test]
fn delete_line_removes_the_line_and_the_break_before_it() {
    let mut ed = at("one\ntwo\nthree", 5, 5);
    ed.apply(Command::DeleteLines, 1.0);
    assert_eq!(ed.text(), "one\nthree");
    assert_eq!(sel(&ed), (5, 5));
}

#[test]
fn delete_line_on_the_first_line_removes_the_break_after_it() {
    let mut ed = at("one\ntwo", 1, 1);
    ed.apply(Command::DeleteLines, 1.0);
    assert_eq!(ed.text(), "two");
    assert_eq!(sel(&ed), (1, 1));
}

#[test]
fn delete_line_on_the_last_line_leaves_the_caret_at_the_end_of_the_line_above() {
    let mut ed = at("one\ntwo", 5, 5);
    ed.apply(Command::DeleteLines, 1.0);
    assert_eq!(ed.text(), "one");
    assert_eq!(sel(&ed), (3, 3));
}

#[test]
fn delete_line_takes_every_selected_line_and_the_only_line_empties_the_file() {
    let mut ed = at("a\nb\nc\nd", 2, 5);
    ed.apply(Command::DeleteLines, 1.0);
    assert_eq!(ed.text(), "a\nd");
    let mut ed = at("only", 2, 2);
    ed.apply(Command::DeleteLines, 1.0);
    assert_eq!(ed.text(), "");
    ed.apply(Command::Undo, 2.0);
    assert_eq!(ed.text(), "only");
}

#[test]
fn select_line_takes_the_whole_line_with_its_break() {
    let mut ed = at("ab\ncd\nef", 4, 4);
    assert!(ed.apply(Command::SelectLine, 1.0));
    assert_eq!(sel(&ed), (3, 6));
    assert_eq!(ed.text(), "ab\ncd\nef");
}

#[test]
fn select_line_over_a_range_and_on_the_last_line() {
    let mut ed = at("ab\ncd\nef", 1, 4);
    ed.apply(Command::SelectLine, 1.0);
    assert_eq!(sel(&ed), (0, 6));
    let mut ed = at("ab\ncd", 4, 4);
    ed.apply(Command::SelectLine, 1.0);
    assert_eq!(sel(&ed), (3, 5));
}

#[test]
fn matching_bracket_jumps_to_the_mate_on_the_same_side() {
    let lex = Lex::c_like();
    let mut ed = at("f(a, [b])", 1, 1);
    ed.apply(Command::MatchBracket(lex), 1.0);
    assert_eq!(sel(&ed), (9, 9));
    ed.apply(Command::MatchBracket(lex), 1.0);
    assert_eq!(sel(&ed), (1, 1));
    // The bracket before the caret: the caret lands before its mate.
    let mut ed = at("(x)", 3, 3);
    ed.apply(Command::MatchBracket(lex), 1.0);
    assert_eq!(sel(&ed), (0, 0));
}

#[test]
fn matching_bracket_ignores_a_bracket_in_a_comment_and_does_nothing_without_a_mate() {
    let mut ed = at("(a /* ) */ b)", 0, 0);
    ed.apply(Command::MatchBracket(Lex::c_like()), 1.0);
    assert_eq!(sel(&ed), (13, 13));
    let mut ed = at("(open", 0, 0);
    assert!(!ed.apply(Command::MatchBracket(Lex::c_like()), 1.0));
    let mut ed = at("plain", 2, 2);
    assert!(!ed.apply(Command::MatchBracket(Lex::c_like()), 1.0));
}
