use std::collections::BTreeSet;

use super::{Rope, fold};

fn spans(text: &str) -> Vec<fold::Span> {
    fold::spans(&Rope::from_str(text))
}

fn lines(spans: &[fold::Span]) -> Vec<(usize, usize)> {
    spans.iter().map(|s| (s.start, s.end)).collect()
}

#[test]
fn a_brace_block_folds_and_a_pair_on_one_line_does_not() {
    let text = "export function greet(name: string): string {\n  return `Hello, ${name}!`\n}\n";
    assert_eq!(lines(&spans(text)), vec![(0, 3)]);
    assert_eq!(fold::opening(&spans(text), 0).map(|s| s.end), Some(3));
    assert!(spans("const x = { a: 1 }\n").is_empty());
}

#[test]
fn braces_inside_strings_templates_and_comments_are_not_folds() {
    let text = "const a = \"{ not a block\"\nconst b = '{'\nconst c = `Hello ${\n  name\n}`\n// {\n/*\n{\n*/\nconst ok = {\n  n: 1\n}\n";
    let found = lines(&spans(text));
    assert_eq!(
        found,
        vec![(2, 5), (6, 9), (9, 12)],
        "interpolation, the comment, then the real block"
    );
}

#[test]
fn nested_blocks_fold_separately() {
    let text = "function f() {\n  if (ok) {\n    return 1\n  }\n}\n";
    assert_eq!(lines(&spans(text)), vec![(0, 5), (1, 4)]);
    assert_eq!(
        fold::opening(&spans(text), 0).map(|s| (s.start, s.end)),
        Some((0, 5))
    );
    assert_eq!(
        fold::opening(&spans(text), 1).map(|s| (s.start, s.end)),
        Some((1, 4))
    );
}

#[test]
fn a_block_comment_and_a_colon_block_fold() {
    let comment = "/*\n  note\n*/\nlet x = 1\n";
    assert_eq!(lines(&spans(comment)), vec![(0, 3)]);
    let python = "def f():\n    return 1\n    return 2\n\nx = 1\n";
    let py = fold::spans_with(
        &Rope::from_str(python),
        fold::Lex::for_language(Some("python")),
    );
    assert_eq!(lines(&py), vec![(0, 3)]);
    let yaml = "title: Doc\nitems:\n  - one\n  - two\nstatus: draft\n";
    let yml = fold::spans_with(&Rope::from_str(yaml), fold::Lex::for_language(Some("yaml")));
    assert_eq!(lines(&yml), vec![(1, 4)]);
    let ts = "switch (x) {\n case 1:\n foo()\n break\n}\n";
    let script = fold::spans_with(
        &Rope::from_str(ts),
        fold::Lex::for_language(Some("typescript")),
    );
    assert_eq!(
        lines(&script),
        vec![(0, 5)],
        "a case label is not an indent fold"
    );
}

#[test]
fn two_lifetimes_on_one_line_do_not_hide_the_brace() {
    let text = "struct S<'a> { x: &'a str,\n}\n";
    let found = fold::spans_with(&Rope::from_str(text), fold::Lex::for_language(Some("rust")));
    assert_eq!(lines(&found), vec![(0, 2)]);
}

#[test]
fn a_python_hash_comment_does_not_close_the_list() {
    let text = "values = [\n    1, # ]\n    2,\n]\n";
    let found = fold::spans_with(
        &Rope::from_str(text),
        fold::Lex::for_language(Some("python")),
    );
    assert_eq!(lines(&found), vec![(0, 4)]);
}

#[test]
fn a_stray_apostrophe_does_not_hide_the_next_block() {
    let rust = "fn f(x: &'a str) {\n    let x = 1;\n}\n";
    assert_eq!(lines(&spans(rust)), vec![(0, 3)]);
    let python = "# don't {\n{\n  x\n}\n";
    assert_eq!(lines(&spans(python)), vec![(1, 4)]);
}

#[test]
fn folding_the_inner_span_does_not_hide_the_longer_one() {
    let text = "foo(function() {\n a\n}, function() {\n b\n})\n";
    let found = spans(text);
    assert!(lines(&found).contains(&(0, 3)));
    assert!(lines(&found).contains(&(0, 5)));
    assert_eq!(
        fold::opening(&found, 0).map(|s| (s.start, s.end)),
        Some((0, 3))
    );
    let mut closed = BTreeSet::new();
    closed.insert(0);
    assert!(fold::hidden(&found, &closed, 1));
    assert!(fold::hidden(&found, &closed, 2));
    assert!(
        !fold::hidden(&found, &closed, 3),
        "the second callback stays"
    );
    assert!(!fold::hidden(&found, &closed, 4));
}

#[test]
fn a_closed_span_hides_the_lines_after_its_start() {
    let text = "fn main() {\n    let x = 1;\n}\n";
    let found = spans(text);
    let mut closed = BTreeSet::new();
    assert!(!fold::hidden(&found, &closed, 1));
    closed.insert(0);
    assert!(!fold::hidden(&found, &closed, 0));
    assert!(fold::hidden(&found, &closed, 1));
    assert!(fold::hidden(&found, &closed, 2));
    assert!(!fold::hidden(&found, &closed, 3));
}
