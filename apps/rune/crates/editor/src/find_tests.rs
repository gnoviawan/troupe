use crate::find::{self, Query};
use crate::{Command, Editor, Selection};

const FIXTURE: &str = include_str!("../fixtures/find.rs");

fn query(text: &str) -> Query {
    Query { text: text.to_owned(), ..Query::default() }
}

fn found(ed: &Editor, q: &Query) -> Vec<String> {
    find::matches(ed.rope(), q).ranges.into_iter().map(|r| ed.rope().slice(r).to_string()).collect()
}

#[test]
fn plain_text_matches_ignore_case_by_default() {
    let ed = Editor::new(FIXTURE);
    let m = find::matches(ed.rope(), &query("total"));
    assert_eq!(m.ranges, [3..8, 80..85, 217..222, 274..279, 396..401, 439..444, 455..460]);
    assert!(!m.capped);
    assert_eq!(find::matches(ed.rope(), &query("TOTAL")).ranges, m.ranges);
    assert_eq!(found(&ed, &query("Totals")), ["Totals", "totals"]);
    let sensitive = Query { case_sensitive: true, ..query("Totals") };
    assert_eq!(found(&ed, &sensitive), ["Totals"]);
}

#[test]
fn whole_words_skip_matches_inside_longer_words() {
    let ed = Editor::new(FIXTURE);
    let whole = Query { whole_word: true, ..query("total") };
    let ranges = find::matches(ed.rope(), &whole).ranges;
    assert_eq!(ranges, [217..222, 274..279, 439..444]);
    assert!(ranges.iter().all(|r| ed.rope().slice(r.clone()) == "total"));
}

#[test]
fn a_regex_query_matches_and_an_invalid_one_matches_nothing() {
    let ed = Editor::new(FIXTURE);
    let re = Query { regex: true, case_sensitive: true, ..query(r"pub (\w+) (\w+)") };
    assert_eq!(found(&ed, &re), ["pub struct Order", "pub struct Line", "pub fn total", "pub fn totals_match"]);
    let anchored = Query { regex: true, ..query(r"^impl") };
    assert_eq!(find::matches(ed.rope(), &anchored).ranges.len(), 1);
    let broken = Query { regex: true, ..query("(unclosed") };
    assert!(!broken.is_valid());
    assert!(find::matches(ed.rope(), &broken).ranges.is_empty());
}

#[test]
fn replace_all_rewrites_every_match_as_one_undo_step() {
    let mut ed = Editor::new(FIXTURE);
    let whole = Query { whole_word: true, case_sensitive: true, ..query("cents") };
    assert_eq!(find::replace_all(&mut ed, &whole, "price", 1.0), 3);
    let text = ed.text();
    assert!(text.contains("pub price: u64,"));
    assert!(text.contains("line.price * u64::from"));
    assert!(text.contains("every line's price times"));
    assert!(text.contains("total_cents"));
    assert_eq!(text.len(), FIXTURE.len());
    ed.apply(Command::Undo, 2.0);
    assert_eq!(ed.text(), FIXTURE);
}

#[test]
fn replace_all_expands_regex_groups() {
    let mut ed = Editor::new("a=1, b=2");
    let re = Query { regex: true, ..query(r"(\w)=(\d)") };
    assert_eq!(find::replace_all(&mut ed, &re, "$2:$1 ($&) $$", 0.0), 2);
    assert_eq!(ed.text(), "1:a (a=1) $, 2:b (b=2) $");
}

#[test]
fn replace_next_replaces_the_selected_match_and_selects_the_next() {
    let mut ed = Editor::new("one two one two one");
    let q = query("one");
    assert!(!find::replace_next(&mut ed, &q, "1", 0.0));
    assert_eq!(ed.selection(), Selection { anchor: 0, head: 3 });
    assert!(find::replace_next(&mut ed, &q, "1", 0.0));
    assert_eq!(ed.text(), "1 two one two one");
    assert_eq!(ed.selection(), Selection { anchor: 6, head: 9 });
}

#[test]
fn matches_stop_at_the_limit() {
    let ed = Editor::new(&"x ".repeat(1500));
    let m = find::matches(ed.rope(), &query("x"));
    assert_eq!((m.ranges.len(), m.capped), (find::MATCH_LIMIT, true));
}

#[test]
fn next_and_previous_wrap_around() {
    let mut ed = Editor::new("a total, b total");
    let q = query("total");
    let mut step = |from: Selection, backward| {
        ed.apply(Command::Select(from), 0.0);
        find::next_match(&ed, &q, backward)
    };
    assert_eq!(step(Selection { anchor: 2, head: 7 }, false), Some(11..16));
    assert_eq!(step(Selection::caret(12), false), Some(2..7));
    assert_eq!(step(Selection { anchor: 2, head: 7 }, true), Some(11..16));
    assert_eq!(step(Selection::caret(10), true), Some(2..7));
    assert_eq!(find::match_index(&[2..7, 11..16], &(11..16)), 2);
    assert_eq!(find::match_index(&[2..7, 11..16], &(11..15)), 0);
}

#[test]
fn the_steps_go_on_after_the_last_match_that_is_counted() {
    let mut ed = Editor::new(&"x ".repeat(1500));
    ed.apply(Command::Select(Selection { anchor: 1998, head: 1999 }), 0.0);
    assert_eq!(find::matches(ed.rope(), &query("x")).ranges.last(), Some(&(1998..1999)));
    assert_eq!(find::next_match(&ed, &query("x"), false), Some(2000..2001));
    assert_eq!(find::match_from(ed.rope(), &query("x"), 2500), Some(2500..2501));
    assert_eq!(find::match_from(ed.rope(), &query("x"), 2999), Some(0..1));
}

#[test]
fn a_whole_word_is_seen_in_full() {
    // CodeMirror starts to read at the caret, where the rest of a word looks whole.
    let mut ed = Editor::new("aa a");
    ed.apply(Command::Select(Selection::caret(1)), 0.0);
    let whole = Query { whole_word: true, ..query("a") };
    assert_eq!(find::next_match(&ed, &whole, false), Some(3..4));
    // And it gives up at the first match that is no whole word.
    let ed = Editor::new("1A\nfi .");
    let over_lines = Query { regex: true, whole_word: true, ..query(r"\W") };
    assert_eq!(find::matches(ed.rope(), &over_lines).ranges, [2..3, 5..6, 6..7]);
}

#[test]
fn a_group_without_a_match_is_replaced_with_nothing() {
    let mut ed = Editor::new("b");
    let re = Query { regex: true, ..query("(a)?b") };
    assert_eq!(find::replace_all(&mut ed, &re, "[$1]", 0.0), 1);
    assert_eq!(ed.text(), "[]");
}

#[test]
fn a_part_of_a_character_is_found_but_not_replaced() {
    let mut ed = Editor::new("ﬁ fi");
    assert_eq!(find::matches(ed.rope(), &query("i")).ranges, [0..1, 3..4]);
    assert_eq!(find::replace_all(&mut ed, &query("i"), "x", 0.0), 1);
    assert_eq!(ed.text(), "ﬁ fx");
}

#[test]
fn steps_find_matches_that_overlap_and_the_count_does_not() {
    let ed = |at| {
        let mut ed = Editor::new("aaa");
        ed.apply(Command::Select(Selection::caret(at)), 0.0);
        ed
    };
    assert_eq!(found(&ed(0), &query("aa")).len(), 1);
    assert_eq!(find::next_match(&ed(1), &query("aa"), false), Some(1..3));
    assert_eq!(find::next_match(&ed(3), &query("aa"), true), Some(1..3));
    let re = Query { regex: true, ..query("aa") };
    assert_eq!(find::next_match(&ed(1), &re, true), Some(1..3), "round the end, back to the caret");
}

#[test]
fn an_empty_match_is_replaced_but_not_selected_as_you_type() {
    let re = Query { regex: true, whole_word: true, ..query("b*") };
    let mut ed = Editor::new("aa b");
    assert_eq!(find::match_from(ed.rope(), &re, 0), Some(3..4));
    assert_eq!(find::replace_all(&mut ed, &re, "x", 0.0), 4);
    assert_eq!(ed.text(), "xaxax x", "also inside a word");
    let mut ed = Editor::new("one\ntwo");
    assert_eq!(find::replace_all(&mut ed, &Query { regex: true, ..query("^") }, "> ", 0.0), 2);
    assert_eq!(ed.text(), "> one\n> two");
}

#[test]
fn a_group_has_the_longest_number_there_is() {
    let mut ed = Editor::new("abcdefghijk");
    let re = Query { regex: true, ..query(&"(.)".repeat(10)) };
    assert_eq!(find::replace_all(&mut ed, &re, "$10-$1-$11-$100", 0.0), 1);
    assert_eq!(ed.text(), "j-a-a1-j0k");
}

#[test]
fn go_to_line_reads_codemirrors_grammar() {
    let mut ed = Editor::new(FIXTURE);
    let line_start = |ed: &Editor, n: usize| ed.offset_of(n, 1);
    assert_eq!(find::go_to_line(&ed, "14"), Some(line_start(&ed, 14)));
    assert_eq!(find::go_to_line(&ed, "14:9"), Some(line_start(&ed, 14) + 8));
    assert_eq!(find::go_to_line(&ed, "50%"), Some(line_start(&ed, 12)));
    ed.apply(Command::Select(Selection::caret(line_start(&ed, 10))), 0.0);
    assert_eq!(find::go_to_line(&ed, "+3"), Some(line_start(&ed, 13)));
    assert_eq!(find::go_to_line(&ed, "-30"), Some(0));
    assert_eq!(find::go_to_line(&ed, "abc"), None);
    assert_eq!(find::go_to_line(&ed, ""), None);
}

#[test]
fn a_whole_word_is_what_the_language_says() {
    let ed = Editor::new("border-radius: radius");
    let whole = |lang| Query { whole_word: true, words: crate::word_characters(lang), ..query("radius") };
    assert_eq!(find::matches(ed.rope(), &whole(Some("css"))).ranges.first(), Some(&(15..21)));
    assert_eq!(find::matches(ed.rope(), &whole(None)).ranges, [7..13, 15..21]);
}
