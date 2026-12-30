use super::matching::{Lex, bracket, bracket_with, copies};

#[test]
fn a_caret_after_an_opener_highlights_the_pair() {
    let hit = bracket("(a)", 1).expect("the opener");
    assert!(hit.matched);
    assert_eq!(hit.at, 0..1);
    assert_eq!(hit.mate, Some(2..3));
}

#[test]
fn a_caret_before_a_closer_highlights_the_pair() {
    let hit = bracket("(a)", 2).expect("the closer");
    assert!(hit.matched);
    assert_eq!(hit.at, 2..3);
    assert_eq!(hit.mate, Some(0..1));
}

#[test]
fn an_opener_with_no_mate_is_marked_unmatched() {
    let hit = bracket("(a", 1).expect("the opener");
    assert!(!hit.matched);
    assert_eq!(hit.mate, None);
}

#[test]
fn a_bracket_in_code_does_not_match_one_in_a_string_or_a_comment() {
    let text = "(\"(\")";
    let hit = bracket(text, 1).expect("the code opener");
    assert!(hit.matched);
    assert_eq!(hit.mate, Some(4..5));
    let commented = "(\n// )\n";
    let hit = bracket(commented, 1).expect("opener");
    assert!(!hit.matched);
}

#[test]
fn nested_brackets_match_the_inner_pair() {
    let hit = bracket("([])", 2).expect("the inner opener");
    assert!(hit.matched);
    assert_eq!(hit.mate, Some(2..3));
}

#[test]
fn a_selection_highlights_the_other_copies_and_not_itself() {
    let found = copies("banana", 2, 4);
    assert_eq!(found, vec![4..6]);
}

#[test]
fn a_rust_lifetime_does_not_hide_the_closing_paren() {
    let text = "fn f<'a>(x: &'a str) {}";
    let open = text.find('(').unwrap() + 1;
    let lex = Lex::for_language(Some("rust"));
    let hit = bracket_with(text, open, lex).expect("opener");
    assert!(hit.matched, "{hit:?}");
    assert_eq!(hit.mate.map(|r| &text[r]), Some(")"));
}

#[test]
fn a_rust_char_literal_hides_its_bracket() {
    let text = "fn f() { let c = '('; }";
    let open = text.find('(').unwrap() + 1;
    let hit = bracket_with(text, open, Lex::for_language(Some("rust"))).expect("opener");
    assert!(hit.matched, "{hit:?}");
    assert_eq!(hit.mate.map(|r| &text[r]), Some(")"));
}

#[test]
fn an_apostrophe_in_prose_does_not_hide_the_closing_paren() {
    let text = "(don't) it's";
    let hit = bracket_with(text, 1, Lex::for_language(Some("markdown"))).expect("opener");
    assert!(hit.matched, "{hit:?}");
    assert_eq!(
        hit.mate,
        Some(text.find(')').unwrap()..text.find(')').unwrap() + 1)
    );
}

#[test]
fn a_javascript_single_quoted_string_hides_the_bracket_inside_it() {
    let text = "f('a (b)')";
    let hit = bracket_with(text, 2, Lex::for_language(Some("javascript"))).expect("opener");
    assert!(hit.matched, "{hit:?}");
    assert_eq!(hit.mate, Some(text.len() - 1..text.len()));
}

#[test]
fn a_url_in_markdown_still_matches_its_brackets() {
    let text = "[docs](https://example.com)";
    let open = text.find('(').unwrap() + 1;
    let hit = bracket_with(text, open, Lex::for_language(Some("markdown"))).expect("opener");
    assert!(hit.matched, "{hit:?}");
    assert_eq!(hit.mate.map(|r| &text[r]), Some(")"));
    let plain = bracket_with(text, open, Lex::for_language(None)).expect("opener");
    assert!(plain.matched, "{plain:?}");
    for lang in ["html", "json"] {
        let hit = bracket_with(text, open, Lex::for_language(Some(lang))).expect(lang);
        assert!(hit.matched, "{lang} {hit:?}");
    }
}

#[test]
fn a_scss_line_comment_hides_a_bracket_and_css_does_not() {
    let text = "(\n// )\n)";
    let scss = bracket_with(text, 1, Lex::for_language(Some("scss"))).expect("opener");
    assert!(scss.matched, "{scss:?}");
    assert_eq!(scss.mate, Some(text.len() - 1..text.len()));
    let css = bracket_with(text, 1, Lex::for_language(Some("css"))).expect("opener");
    assert!(css.matched, "{css:?}");
    assert_eq!(
        css.mate,
        Some(text.find(')').unwrap()..text.find(')').unwrap() + 1)
    );
}

#[test]
fn a_python_hash_comment_is_not_a_code_bracket() {
    let text = "(\n# )\n)";
    let hit = bracket_with(text, 1, Lex::for_language(Some("python"))).expect("opener");
    assert!(hit.matched, "{hit:?}");
    assert_eq!(hit.mate, Some(text.len() - 1..text.len()));
}

#[test]
fn a_block_comment_that_starts_far_above_the_caret_stays_a_comment() {
    let mut text = String::from("/*");
    text.push_str(&" ".repeat(10_010));
    text.push_str("(*/\n)");
    let close = text.len() - 1;
    let hit = bracket(text.as_str(), close).expect("closer");
    assert!(
        !hit.matched,
        "the paren inside the comment is not the mate: {hit:?}"
    );
}

#[test]
fn an_empty_selection_or_too_many_copies_highlights_nothing() {
    assert!(copies("abc", 1, 1).is_empty());
    let long = "a".repeat(201);
    assert!(copies(&long, 0, 201).is_empty());
    let many = "x ".repeat(102);
    assert!(copies(&many, 0, 1).is_empty());
}
