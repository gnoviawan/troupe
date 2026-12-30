//! Mod-Alt-\ (`indentSelection`) and Mod-Enter (`insertBlankLine`).

use crate::{Command, Editor, Selection};

fn at(text: &str, anchor: usize, head: usize) -> Editor {
    let mut ed = Editor::new(text);
    ed.apply(Command::Select(Selection { anchor, head }), 0.0);
    ed
}

fn all(text: &str) -> Editor {
    at(text, 0, text.chars().count())
}

fn indent(ed: &mut Editor, lang: &'static str) -> bool {
    ed.apply(Command::IndentSelection(Some(lang)), 1.0)
}

#[test]
fn indent_selection_puts_lines_where_their_brackets_do() {
    let mut ed = all("fn f() {\nlet a = 1;\nif a {\nb();\n  }\n    }\n");
    assert!(indent(&mut ed, "rust"));
    assert_eq!(ed.text(), "fn f() {\n  let a = 1;\n  if a {\n    b();\n  }\n}\n");
}

#[test]
fn a_call_and_an_object_opened_on_one_line_are_one_level() {
    let mut ed = all("f(a, {\nx: 1,\n});\nnext();\n");
    indent(&mut ed, "typescript");
    assert_eq!(ed.text(), "f(a, {\n  x: 1,\n});\nnext();\n");
}

#[test]
fn only_the_selected_lines_change_and_they_follow_the_lines_above() {
    let mut ed = at("{\n    a: [\n1,\n2\n]\n}\n", 11, 15);
    indent(&mut ed, "json");
    assert_eq!(ed.text(), "{\n    a: [\n      1,\n      2\n]\n}\n", "line 4 is not selected and keeps its place");
}

#[test]
fn brackets_in_strings_comments_and_templates_do_not_count() {
    let mut ed = all("const a = \"{\";\n// }\n/* {\n*/\nconst b = `\n{`;\nz();\n");
    assert!(!indent(&mut ed, "javascript"), "already at depth 0");
    assert_eq!(ed.text(), "const a = \"{\";\n// }\n/* {\n*/\nconst b = `\n{`;\nz();\n");
    let mut ed = all("fn f<'a>() {\nlet c = '{';\n}\n");
    indent(&mut ed, "rust");
    assert_eq!(ed.text(), "fn f<'a>() {\n  let c = '{';\n}\n");
}

#[test]
fn blank_lines_lose_their_whitespace_and_tabs_become_spaces() {
    let mut ed = all("a {\n\t\n\tb: 1;\n}\n");
    indent(&mut ed, "css");
    assert_eq!(ed.text(), "a {\n\n  b: 1;\n}\n");
}

#[test]
fn a_caret_indents_its_own_line_and_the_selection_follows_the_text() {
    let mut ed = at("{\nab\n}", 4, 4);
    indent(&mut ed, "json");
    assert_eq!(ed.text(), "{\n  ab\n}");
    assert_eq!(ed.selection(), Selection::caret(6));
}

#[test]
fn a_selection_ending_at_a_line_start_leaves_that_line_alone() {
    let mut ed = at("{\na\nb\n}", 2, 4);
    indent(&mut ed, "json");
    assert_eq!(ed.text(), "{\n  a\nb\n}");
}

#[test]
fn languages_without_brace_blocks_and_files_with_no_grammar_change_nothing() {
    for lang in ["python", "yaml", "html", "markdown", "astro"] {
        let mut ed = all("a:\nb\n");
        assert!(!indent(&mut ed, lang), "{lang}");
    }
    let mut ed = all("{\na\n}");
    assert!(!ed.apply(Command::IndentSelection(None), 1.0));
}

#[test]
fn indent_selection_is_one_undo_step() {
    let mut ed = all("{\na\nb\n}");
    indent(&mut ed, "json");
    ed.apply(Command::Undo, 2.0);
    assert_eq!(ed.text(), "{\na\nb\n}");
}

#[test]
fn mod_enter_opens_a_line_below_whatever_the_caret_column() {
    let mut ed = at("  let a = 1;\nnext", 5, 5);
    ed.apply(Command::InsertBlankLine, 1.0);
    assert_eq!(ed.text(), "  let a = 1;\n  \nnext");
    assert_eq!(ed.selection(), Selection::caret(15));
}

#[test]
fn mod_enter_after_an_opening_bracket_indents_one_unit_more() {
    let mut ed = at("fn f() {", 2, 2);
    ed.apply(Command::InsertBlankLine, 1.0);
    assert_eq!(ed.text(), "fn f() {\n  ");
    assert_eq!(ed.selection(), Selection::caret(11));
}

#[test]
fn mod_enter_on_a_whitespace_line_hands_its_whitespace_to_the_new_line() {
    let mut ed = at("a\n    \nb", 4, 4);
    ed.apply(Command::InsertBlankLine, 1.0);
    assert_eq!(ed.text(), "a\n\n    \nb");
    assert_eq!(ed.selection(), Selection::caret(7));
}

#[test]
fn mod_enter_goes_below_the_last_line_of_a_selection_and_undoes_in_one_step() {
    let mut ed = at("a\nb\nc", 0, 3);
    ed.apply(Command::InsertBlankLine, 1.0);
    assert_eq!(ed.text(), "a\nb\n\nc");
    ed.apply(Command::Undo, 2.0);
    assert_eq!(ed.text(), "a\nb\nc");
}
