//! Toggle line and block comment against `@codemirror/commands` 6.10's `comment.ts`, with the
//! tokens the React editor's grammars give each language.

use crate::comment::{Tokens, tokens_at};
use crate::{Command, Editor, Rope, Selection};

fn at(text: &str, anchor: usize, head: usize) -> Editor {
    let mut ed = Editor::new(text);
    ed.apply(Command::Select(Selection { anchor, head }), 0.0);
    ed
}

fn sel(ed: &Editor) -> (usize, usize) {
    let s = ed.selection();
    (s.anchor, s.head)
}

fn toggle(ed: &mut Editor, lang: &'static str) -> bool {
    ed.apply(Command::ToggleComment(Some(lang)), 1.0)
}

#[test]
fn tokens_follow_the_grammars_the_react_editor_loads() {
    let t = |lang: Option<&str>| tokens_at(lang, &Rope::from_str(""), 0);
    assert_eq!(t(Some("typescript")), t(Some("rust")));
    assert_eq!(t(Some("typescript")).line, Some("//"));
    assert_eq!(t(Some("typescript")).block, Some(("/*", "*/")));
    assert_eq!(t(Some("css")), Tokens { line: None, block: Some(("/*", "*/")) });
    assert_eq!(t(Some("python")).line, Some("#"));
    assert_eq!(t(Some("yaml")), t(Some("python")));
    assert_eq!(t(Some("markdown")).block, Some(("<!--", "-->")));
    assert_eq!(t(Some("astro")).line, Some("//"));
    assert_eq!(t(Some("astro")).block, Some(("<!--", "-->")));
    // JSON has a grammar without comments; TOML, Go, shell and XML have no grammar.
    assert_eq!(t(Some("json")), Tokens::default());
    assert_eq!(t(None), Tokens::default());
}

#[test]
fn html_takes_the_tokens_of_the_script_or_style_around_the_caret() {
    let html = "<p>x</p>\n<script>\nlet a\n</script>\n<style>\na {}\n</style>\n<b></b>";
    let rope = Rope::from_str(html);
    let line = |n: usize| rope.line_to_char(n);
    assert_eq!(tokens_at(Some("html"), &rope, line(0)).block, Some(("<!--", "-->")));
    assert_eq!(tokens_at(Some("html"), &rope, line(2)).line, Some("//"));
    assert_eq!(tokens_at(Some("html"), &rope, line(5)).block, Some(("/*", "*/")));
    assert_eq!(tokens_at(Some("html"), &rope, line(5)).line, None);
    assert_eq!(tokens_at(Some("html"), &rope, line(7)).block, Some(("<!--", "-->")));
}

#[test]
fn toggle_comments_a_line_then_uncomments_it_and_moves_the_caret_with_the_text() {
    let mut ed = at("let a = 1\nlet b = 2", 4, 4);
    assert!(toggle(&mut ed, "typescript"));
    assert_eq!(ed.text(), "// let a = 1\nlet b = 2");
    assert_eq!(sel(&ed), (7, 7));
    assert!(toggle(&mut ed, "typescript"));
    assert_eq!(ed.text(), "let a = 1\nlet b = 2");
    assert_eq!(sel(&ed), (4, 4));
}

#[test]
fn toggle_uses_the_shallowest_indent_of_the_selected_lines_and_skips_blank_ones() {
    let mut ed = at("  a\n\n    b\nc", 0, 9);
    toggle(&mut ed, "python");
    assert_eq!(ed.text(), "  # a\n\n  #   b\nc");
    toggle(&mut ed, "python");
    assert_eq!(ed.text(), "  a\n\n    b\nc");
}

#[test]
fn a_selection_ending_at_a_line_start_leaves_that_line_alone() {
    let mut ed = at("a\nb\nc", 0, 4);
    toggle(&mut ed, "rust");
    assert_eq!(ed.text(), "// a\n// b\nc");
}

#[test]
fn a_mixed_selection_comments_every_line_again_before_it_uncomments() {
    let mut ed = at("// a\nb", 0, 6);
    toggle(&mut ed, "rust");
    assert_eq!(ed.text(), "// // a\n// b");
}

#[test]
fn a_single_blank_line_is_commented_but_blank_lines_in_a_block_are_not() {
    let mut ed = at("\n", 0, 0);
    toggle(&mut ed, "yaml");
    assert_eq!(ed.text(), "# \n");
}

#[test]
fn uncomment_drops_one_space_after_the_token_only() {
    let mut ed = at("//a\n//  b", 0, 8);
    toggle(&mut ed, "typescript");
    assert_eq!(ed.text(), "a\n b");
}

#[test]
fn a_language_with_block_comments_only_wraps_the_selected_lines() {
    let mut ed = at("a {}\n  b {}", 0, 10);
    toggle(&mut ed, "css");
    assert_eq!(ed.text(), "/* a {}\n  b {} */");
    toggle(&mut ed, "css");
    assert_eq!(ed.text(), "a {}\n  b {}");
}

#[test]
fn markdown_and_html_comment_a_line_with_html_tokens() {
    let mut ed = at("# title\ntext", 2, 2);
    toggle(&mut ed, "markdown");
    assert_eq!(ed.text(), "<!-- # title -->\ntext");
    toggle(&mut ed, "markdown");
    assert_eq!(ed.text(), "# title\ntext");
}

#[test]
fn a_language_without_comment_tokens_changes_nothing() {
    for lang in ["json", "toml"] {
        let mut ed = at("{}", 0, 0);
        assert!(!toggle(&mut ed, lang));
        assert!(!ed.apply(Command::ToggleBlockComment(Some(lang)), 1.0));
    }
    let mut ed = at("x", 0, 0);
    assert!(!ed.apply(Command::ToggleComment(None), 1.0));
    assert!(!ed.can_undo());
}

#[test]
fn toggle_block_comment_wraps_the_selection_and_unwraps_it() {
    let mut ed = at("let a = 1", 4, 9);
    assert!(ed.apply(Command::ToggleBlockComment(Some("typescript")), 1.0));
    assert_eq!(ed.text(), "let /* a = 1 */");
    let (from, to) = (ed.text().find("/*").unwrap(), ed.text().len());
    ed.apply(Command::Select(Selection { anchor: from, head: to }), 2.0);
    ed.apply(Command::ToggleBlockComment(Some("typescript")), 3.0);
    assert_eq!(ed.text(), "let a = 1");
}

#[test]
fn toggle_block_comment_unwraps_a_comment_just_outside_the_selection() {
    let mut ed = at("x /* a */ y", 5, 6);
    ed.apply(Command::ToggleBlockComment(Some("css")), 1.0);
    assert_eq!(ed.text(), "x a y");
}

#[test]
fn toggle_block_comment_at_a_caret_inserts_an_empty_comment() {
    let mut ed = at("ab", 1, 1);
    ed.apply(Command::ToggleBlockComment(Some("css")), 1.0);
    assert_eq!(ed.text(), "a/*  */b");
}

#[test]
fn comment_edits_are_one_undo_step_and_do_not_join_typing() {
    let mut ed = at("a", 0, 0);
    ed.apply(Command::Insert("b".into()), 0.0);
    toggle(&mut ed, "rust");
    assert_eq!(ed.text(), "// ba");
    ed.apply(Command::Undo, 1.1);
    assert_eq!(ed.text(), "ba");
}
