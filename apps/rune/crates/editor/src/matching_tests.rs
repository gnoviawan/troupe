use super::matching::{bracket, copies};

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
fn an_empty_selection_or_too_many_copies_highlights_nothing() {
    assert!(copies("abc", 1, 1).is_empty());
    let long = "a".repeat(201);
    assert!(copies(&long, 0, 201).is_empty());
    let many = "x ".repeat(102);
    assert!(copies(&many, 0, 1).is_empty());
}
