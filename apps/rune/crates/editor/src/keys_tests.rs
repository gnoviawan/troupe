//! Enter, Shift+Tab, undo and redo where `tests/codemirror.rs` has no recordings: Rune does more
//! than CodeMirror there on purpose, or CodeMirror guesses.

use crate::{Command, Editor, Motion, Selection};

fn editor(text: &str, at: usize) -> Editor {
    let mut ed = Editor::new(text);
    ed.apply(Command::Select(Selection::caret(at)), 0.0);
    ed
}

/// The text after `command` with the caret as `|`; the caret starts at the `|` of `text`.
fn after(command: Command, text: &str) -> String {
    let at = text.chars().position(|c| c == '|').expect("a caret");
    let mut ed = editor(&text.replacen('|', "", 1), at);
    ed.apply(command, 1.0);
    let mut out = ed.text();
    let caret = ed.rope().char_to_byte(ed.selection().head);
    out.insert(caret, '|');
    out
}

#[test]
fn enter_leaves_no_spaces_behind() {
    let enter = |text| after(Command::Newline, text);
    assert_eq!(enter("a|  b"), "a\n|b", "the spaces after the caret go");
    assert_eq!(enter("x\n    |"), "x\n\n    |", "a line of only spaces is left empty");
    assert_eq!(enter("x\n  |  b"), "x\n\n    |b", "and so is the one before the text");
    assert_eq!(enter("\ta|"), "\ta\n\t|", "a tab is kept");
}

#[test]
fn enter_after_a_bracket_goes_one_step_deeper() {
    let enter = |text| after(Command::Newline, text);
    assert_eq!(enter("  f(|"), "  f(\n    |");
    assert_eq!(enter("{ |a }"), "{ \n  |a }");
    assert_eq!(enter("  {|}"), "  {\n    |\n  }");
    assert_eq!(enter("  { | }"), "  {\n    |\n  }", "with spaces between them");
    assert_eq!(enter("(|]"), "(\n  |]", "not a pair");
    assert_eq!(enter("(\n|x"), "(\n\n|x", "the bracket is on another line");
    assert_eq!(after(Command::InsertBlankLine, "f|oo( "), "foo( \n  |");
}

#[test]
fn shift_tab_keeps_the_tabs_it_does_not_take() {
    let outdent = |text| after(Command::Outdent, text);
    assert_eq!(outdent("\t  a|"), "\ta|");
    assert_eq!(outdent("\t|a"), "|a");
    assert_eq!(outdent("  \t|a"), "  |a");
    assert_eq!(outdent("|    a"), "|  a");
}

#[test]
fn delete_lines_keeps_the_column_by_characters() {
    assert_eq!(after(Command::DeleteLines, "ab|c\ne\u{301}xyz"), "e\u{301}x|yz");
    assert_eq!(after(Command::DeleteLines, "e\u{301}b|c\nwxyz"), "wx|yz");
}

#[test]
fn redo_goes_back_to_the_edit() {
    let mut ed = editor("one two", 3);
    ed.apply(Command::Insert("x".into()), 0.0);
    ed.apply(Command::Insert("y".into()), 0.1);
    ed.apply(Command::Move { motion: Motion::DocEnd, extend: false }, 0.2);
    ed.apply(Command::Undo, 1.0);
    assert_eq!((ed.text().as_str(), ed.selection()), ("one two", Selection::caret(3)));
    ed.apply(Command::Move { motion: Motion::DocStart, extend: false }, 1.1);
    ed.apply(Command::Redo, 1.2);
    assert_eq!((ed.text().as_str(), ed.selection()), ("onexy two", Selection::caret(5)));
    ed.apply(Command::Move { motion: Motion::DocEnd, extend: false }, 1.3);
    ed.apply(Command::Undo, 1.4);
    assert_eq!(ed.selection(), Selection::caret(3));
}

#[test]
fn an_edit_that_changes_nothing_is_no_undo_step() {
    let mut ed = editor("a", 0);
    ed.apply(Command::DeleteLines, 0.0);
    ed.apply(Command::DeleteLines, 2.0);
    ed.apply(Command::Undo, 4.0);
    assert_eq!(ed.text(), "a");
}

/// The text after each command, 0.1 seconds apart, and one undo.
fn undone(text: &str, at: usize, commands: &[Command]) -> String {
    let mut ed = editor(text, at);
    for (i, command) in commands.iter().enumerate() {
        ed.apply(command.clone(), 0.1 * i as f64);
    }
    ed.apply(Command::Undo, 9.0);
    ed.text()
}

#[test]
fn edits_join_when_they_touch() {
    let typed = |text: &str| Command::Insert(text.into());
    let to = |at| Command::Select(Selection::caret(at));
    assert_eq!(undone("ab", 1, &[typed("x"), typed("y"), Command::Backspace]), "ab", "typing and deleting");
    assert_eq!(undone("ab", 1, &[typed("pasted"), typed("x")]), "ab", "typing after a paste");
    assert_eq!(undone("ab", 1, &[typed("x"), Command::Newline]), "axb", "Enter");
    assert_eq!(undone("ab", 1, &[typed("x"), to(0), to(2), typed("y")]), "axb", "the caret was moved");
    assert_eq!(undone("    a", 5, &[Command::Outdent, Command::Outdent]), "    a", "Shift+Tab");
    assert_eq!(undone("    ab", 6, &[Command::Outdent, Command::Backspace]), "  ab", "not beside the indent");
    assert_eq!(undone("a\nb\nc", 0, &[Command::DeleteLines, Command::DeleteLines]), "a\nb\nc", "lines");
}

#[test]
fn an_edit_joins_where_the_step_changed_something() {
    // The second Shift+Tab changes the first line only. Backspace touches what the first one did
    // to the second line, which has moved up by two since.
    let mut ed = Editor::new("    word\n  b");
    ed.apply(Command::Select(Selection { anchor: 8, head: 11 }), 0.0);
    for (i, command) in [Command::Outdent, Command::Outdent, Command::Backspace].into_iter().enumerate() {
        ed.apply(command, 0.1 * i as f64);
    }
    assert_eq!(ed.text(), "wordb");
    ed.apply(Command::Undo, 9.0);
    assert_eq!(ed.text(), "    word\n  b");

    // Moved lines changed at their ends only, so an edit in their middle is on its own.
    assert_eq!(undone("one two\nx", 3, &[Command::MoveLines { down: true }, Command::Insert("y".into())]), "x\none two");
}

#[test]
fn replacing_nothing_still_moves_the_caret() {
    let mut ed = editor("abc", 3);
    ed.replace(0..0, "", 0.0);
    assert_eq!((ed.selection(), ed.can_undo()), (Selection::caret(0), false));
}

#[test]
fn many_lines_go_back_at_once() {
    let text = "        ab\n".repeat(50_000);
    let mut ed = Editor::new(&text);
    ed.apply(Command::SelectAll, 0.0);
    for i in 0..4 {
        ed.apply(Command::Outdent, 0.1 * f64::from(i));
    }
    assert_eq!(ed.text(), "ab\n".repeat(50_000));
    ed.apply(Command::Undo, 9.0);
    assert_eq!(ed.text(), text);
}

#[test]
fn typing_after_a_restored_draft_is_a_step_of_its_own() {
    let mut ed = editor("disk", 4);
    ed.reset("the draft", 0.0);
    ed.apply(Command::Insert("x".into()), 0.1);
    ed.apply(Command::Undo, 9.0);
    assert_eq!(ed.text(), "the draft");
}

#[test]
fn redo_selects_what_an_edit_of_several_lines_left() {
    let mut ed = Editor::new("e\u{301}a\nb\nc");
    ed.apply(Command::Select(Selection { anchor: 5, head: 1 }), 0.0);
    ed.apply(Command::Indent, 0.0);
    let left = (ed.text(), ed.selection());
    assert_eq!(left, ("  e\u{301}a\n  b\nc".to_owned(), Selection { anchor: 9, head: 3 }));
    ed.apply(Command::Undo, 1.0);
    ed.apply(Command::Redo, 2.0);
    assert_eq!((ed.text(), ed.selection()), left);
}
