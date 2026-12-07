//! `newCount` on the "Scroll to latest" button: rows that arrived since the reader left the end.

use super::latest::{badge_text, label};
use super::{Reader, Row, RowKind};

fn rows(keys: &[&str]) -> Vec<Row> {
    keys.iter().map(|k| Row { key: (*k).to_owned(), kind: RowKind::Worktree }).collect()
}

#[test]
fn at_the_end_everything_is_seen() {
    let reader = Reader::default();
    assert_eq!(reader.unseen_rows("c", &rows(&["a", "b"]), false), 0);
    assert_eq!(reader.unseen_rows("c", &rows(&["a", "b", "c"]), false), 0, "pinned: new rows are seen at once");
}

#[test]
fn rows_that_arrive_while_scrolled_up_are_new_until_the_reader_is_back() {
    let reader = Reader::default();
    reader.unseen_rows("c", &rows(&["a", "b"]), false);
    assert_eq!(reader.unseen_rows("c", &rows(&["a", "b"]), true), 0, "leaving the end adds nothing");
    assert_eq!(reader.unseen_rows("c", &rows(&["a", "b", "c", "d"]), true), 2);
    assert_eq!(reader.unseen_rows("c", &rows(&["a", "b", "c", "d"]), false), 0, "back at the end");
    assert_eq!(reader.unseen_rows("c", &rows(&["a", "b", "c", "d"]), true), 0, "and they stay seen");
}

#[test]
fn an_older_page_loaded_above_is_not_new() {
    let reader = Reader::default();
    reader.unseen_rows("c", &rows(&["m3", "m4"]), false);
    assert_eq!(reader.unseen_rows("c", &rows(&["m1", "m2", "m3", "m4"]), true), 0, "two older rows above");
    assert_eq!(reader.unseen_rows("c", &rows(&["m1", "m2", "m3", "m4", "m5"]), true), 1, "one live row below");
}

#[test]
fn sessions_count_apart() {
    let reader = Reader::default();
    reader.unseen_rows("a", &rows(&["x"]), false);
    reader.unseen_rows("b", &rows(&["y"]), false);
    assert_eq!(reader.unseen_rows("a", &rows(&["x", "x2"]), true), 1);
    assert_eq!(reader.unseen_rows("b", &rows(&["y"]), true), 0);
}

#[test]
fn the_badge_caps_at_99_and_the_label_says_how_many() {
    assert_eq!(badge_text(7), "7");
    assert_eq!(badge_text(99), "99");
    assert_eq!(badge_text(100), "99+");
    assert_eq!(label(0), "Scroll to latest");
    assert_eq!(label(3), "Scroll to latest (3 new)");
    assert_eq!(label(120), "Scroll to latest (120 new)", "the spoken count is not capped");
}
