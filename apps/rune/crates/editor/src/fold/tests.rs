use std::collections::BTreeSet;

use crate::{Rope, fold};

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

fn folds(path: &str, text: &str) -> Vec<(usize, usize)> {
    lines(&fold::spans_with(&Rope::from_str(text), fold::Lex::for_path(path)))
}

#[test]
fn a_regular_expression_hides_no_fold_after_it() {
    let quote = "const a = x.replace(/[\"'`{/]/g, '')\nfunction f() {\n  a\n}\n";
    assert_eq!(folds("a.ts", quote), [(1, 4)]);
    assert_eq!(folds("a.ts", "f(/`/)\nif (a) {\n  b\n}\n"), [(1, 4)]);
    assert_eq!(folds("a.ts", "return /\\/`/\n{\n}\n"), [(1, 3)], "after a keyword");
    assert_eq!(folds("a.ts", "a(/[/`]/)\n{\n}\n"), [(1, 3)], "a slash in a class");
    assert_eq!(folds("a.ts", "a = b / g(`/`)\n{\n}\n"), [(1, 3)], "a division");
}

#[test]
fn a_bracket_without_a_mate_hides_no_fold_around_it() {
    assert_eq!(folds("a.ts", "function f() {\n  g(\n}\nfunction h() {\n}\n"), [(0, 3), (3, 5)]);
}

#[test]
fn tags_fold() {
    let jsx = "return (\n  <Card\n    a={1}\n    b=\"it's >\"\n  >\n    don't {\n      x\n    }\n    <b>y</b>\n    <Row\n      c\n    />\n  </Card>\n)\n";
    assert_eq!(folds("a.tsx", jsx), [(0, 14), (1, 5), (4, 13), (5, 8), (9, 12)]);
    assert_eq!(folds("a.tsx", "const f = <T,>(a: T) => {\n  return a < b\n}\n"), [(0, 3)], "type parameters");
    assert_eq!(folds("a.tsx", "const f = <T,>(a: T) => [\n  a\n]\n"), [(0, 3)], "and what comes after them");
    assert_eq!(folds("a.html", "<div>\n<p>a\n</div>\n</p>\n"), [(0, 3)], "an element ends with the one around it");
    assert_eq!(folds("a.tsx", "<>\n  <a href='/' />\n</>\n"), [(0, 3)], "a fragment");
    let html = "<html>\n<!-- <p>\n -->\n<ul>\n<li>a\n<br>\n</ul>\n<script>\nif (a) {\n}\n</script>\n</html>\n";
    assert_eq!(folds("a.html", html), [(0, 12), (3, 7), (7, 11), (8, 10)]);
}

#[test]
fn strings_and_comments_of_rust_and_python() {
    let rust = "let a = r#\"{\"\n{\"#;\nlet b = \"\n {\";\n/* /* */ {\n*/\nlet c = '\"';\nfn f() {\n}\n";
    assert_eq!(folds("a.rs", rust), [(0, 2), (2, 4), (4, 6), (7, 9)]);
    let python = "def f(\n  a,\n):  # why\n    \"\"\"One\n\nTwo {\n    \"\"\"\n    return {\n'a':\n1}\n\nx = 1\n";
    assert_eq!(folds("a.py", python), [(0, 3), (2, 10), (3, 7), (7, 10)]);
    assert_eq!(folds("a.py", "def f():\n    a = \"\"\"\nx\"\"\"\n    b\n"), [(0, 4), (1, 3)], "a string's lines are no code");
    assert_eq!(folds("a.css", "a { b: url(//c) } [\n]\n"), [(0, 2)]);
    assert_eq!(folds("a.css", ".a {\n  b: url(https://c);\n}\n"), [(0, 3)]);
}

#[test]
fn sections_and_keys_fold() {
    let markdown = "# A\n\ntext (\nmore\n\n## B\n\n```sh\n# no\n```\n\n# C\n";
    assert_eq!(folds("a.md", markdown), [(0, 10), (2, 4), (5, 10), (7, 10)]);
    assert_eq!(folds("a.md", "> # A\n> b\n\nc\n"), [(0, 2)], "a heading in a quote ends with it");
    assert_eq!(folds("a.yml", "a:\n  [ //x ]\nb:\n  c ]\n"), [(0, 2), (2, 4)], "no comment");
    let yaml = "on:\n- a/**\n- b\nrun: |\n  if {\n\n # x\nlist:\n  - name: a\n    with: 1\n  # not this\nend: [\n  1\n]\n";
    assert_eq!(folds("a.yml", yaml), [(0, 3), (3, 7), (7, 10), (8, 10), (11, 14)]);
}

#[test]
fn what_looks_like_a_tag_or_ends_a_block() {
    assert_eq!(folds("a.py", "def f():\n    pass\n\"\"\"outside\nmore\n\"\"\"\nx = 1\n"), [(0, 2), (2, 5)], "a string beside the block");
    assert_eq!(folds("a.tsx", "const f = <T ,>(x: T) => [\n  x,\n]\n"), [(0, 3)]);
    assert_eq!(folds("a.tsx", "const f = <T extends U>(x: T) => [\n  x,\n]\n"), [(0, 3)]);
    assert_eq!(folds("a.tsx", "const f = <Row extended>\n  [\n  ]\n</Row>\n"), [(0, 4)], "an attribute");
    let area = "<section>\n<textarea>\n</section>\n</textarea>\nx\n</section>\n";
    assert_eq!(folds("a.html", area), [(0, 6), (1, 4)]);
    assert_eq!(folds("a.html", "<script>\n'</scripts>'\n[\n]\n</script>\n"), [(0, 5), (2, 4)]);
}

#[test]
fn a_long_file_is_read_quickly() {
    for (path, part) in [("a.tsx", "<A b={'c'}>d / e</A>;\n"), ("a.py", "if a:\n    b\n"), ("a.md", "# A\n\n- b\n"), ("a.html", "<p>\n<br>"), ("a.yml", "a:\n- b: 1\n"), ("a.rs", "'a {\n"), ("a.ts", "("), ("b.html", "<a>")] {
        let text = Rope::from_str(&(part.repeat(300_000 / part.len()) + &if part == "(" { "}" } else { "</b>" }.repeat(75_000)));
        let started = std::time::Instant::now();
        assert!(fold::spans_with(&text, fold::Lex::for_path(path)).len() < 200_000);
        let took = started.elapsed().as_secs_f64();
        assert!(took < 5.0, "{path} took {took} s");
    }
}
