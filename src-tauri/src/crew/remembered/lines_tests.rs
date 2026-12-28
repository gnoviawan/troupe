#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

const FRIDAY: &str = "- Invoices go out on Fridays <!-- crew-note:inv added:1 -->";
const MONDAY: &str = "- Invoices go out on Mondays <!-- crew-note:inv added:2 -->";
const SHOP: &str = "- The shop opens at nine <!-- crew-note:shop added:1 -->";

fn file(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// What was, what is, and the line above.
fn found(was: &[&str], now: &[&str]) -> Vec<(Option<String>, Option<String>, Option<String>)> {
    let found = changes(&file(was), &file(now)).into_iter();
    found
        .map(|change| {
            let said = |line: Option<Line>| line.and_then(|line| line.said());
            (said(change.before), said(change.after), change.below)
        })
        .collect()
}

fn some(text: &str) -> Option<String> {
    Some(text.to_string())
}

#[test]
fn added_changed_and_removed_notes_are_told_apart() {
    let friday = some("Invoices go out on Fridays");
    assert_eq!(
        found(&[SHOP], &[SHOP, FRIDAY]),
        [(None, friday.clone(), some("shop"))]
    );
    assert_eq!(
        found(&[FRIDAY, SHOP], &[SHOP]),
        [(friday.clone(), None, None)]
    );
    assert_eq!(
        found(&[FRIDAY, SHOP], &[MONDAY, SHOP]),
        [(friday, some("Invoices go out on Mondays"), None)]
    );
}

#[test]
fn what_is_no_note_and_what_only_moved_is_no_change() {
    assert!(found(&[FRIDAY, SHOP], &[SHOP, FRIDAY]).is_empty());
    assert!(found(&[], &["# Notes", "---", ""]).is_empty());
    // An agent that writes the time anew.
    let again = FRIDAY.replace("added:1", "added:9");
    assert!(found(&[FRIDAY], &[&again]).is_empty());
}

#[test]
fn a_line_without_a_mark_reads_without_its_bullet() {
    assert_eq!(
        found(&[], &["- Likes tea"]),
        [(None, some("Likes tea"), None)]
    );
}

#[test]
fn of_two_same_lines_one_can_go() {
    let same = ["- Likes tea", "- Likes tea"];
    assert_eq!(found(&same, &same[..1]).len(), 1);
}

#[test]
fn a_change_goes_back_to_where_it_was() {
    let was = file(&["# Notes", SHOP, FRIDAY, "- Last"]);
    let now = file(&["# Notes", SHOP, "- Last"]);
    let change = changes(&was, &now).remove(0);
    let raw = change.before.as_ref().unwrap().raw.clone();
    let below = change.below.as_deref();
    let back = swapped(&now, None, raw.as_deref(), below).unwrap();
    assert_eq!(back, was);
    // And out again, exactly that line.
    assert_eq!(
        swapped(&back, change.before.as_ref(), None, below).unwrap(),
        now
    );
    assert_eq!(
        swapped(&back, None, raw.as_deref(), below),
        None,
        "it is there"
    );
}

#[test]
fn a_note_that_was_changed_meanwhile_is_left_alone() {
    let added = changes("", &file(&[FRIDAY])).remove(0).after;
    assert_eq!(swapped(&file(&[MONDAY]), added.as_ref(), None, None), None);
    assert_eq!(swapped("", added.as_ref(), None, None), None);
    // Another note of that name took its place.
    assert_eq!(swapped(&file(&[MONDAY]), None, Some(FRIDAY), None), None);
}

#[test]
fn a_note_goes_to_the_end_when_the_line_above_it_is_gone() {
    let back = swapped("- One\r\n- Two", None, Some(FRIDAY), Some("gone")).unwrap();
    assert_eq!(back, format!("- One\r\n- Two\r\n{FRIDAY}\r\n"));
}
