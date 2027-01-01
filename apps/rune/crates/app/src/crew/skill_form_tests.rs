//! Lines that are typed, pasted and taken out, whose they are, and what the host says while something
//! is typed.

use serde_json::json;

use super::*;
use crate::crew::{skill_detail as detail, skill_invoices as invoices, skill_words as words};

const TOTAL: Field = Field::Line(Part::Steps, 1);

fn host(rev: u64, total: &str) -> CrewSkillDetail {
    serde_json::from_value(detail(&invoices(&json!({"rev": rev})), &words(total))).expect("a skill")
}

fn opened() -> SkillSheet {
    let mut sheet = SkillSheet::new(1, "bima", Of::Skill("invoices".into()));
    sheet.heard(host(3, "Put the total on top."));
    sheet
}

fn put(sheet: &mut SkillSheet, field: Field, words: &str) -> Option<Field> {
    sheet.edit(field).expect("the field").replace_text(words);
    sheet.typed(field)
}

fn steps(sheet: &SkillSheet) -> Vec<&str> {
    sheet.part(Part::Steps).iter().map(|row| row.text.as_str()).collect()
}

#[test]
fn a_pasted_list_becomes_a_row_for_each_line() {
    let mut sheet = SkillSheet::new(1, "bima", Of::New);
    let last = put(&mut sheet, Field::Line(Part::Steps, 0), "1. Take the list\r\n2. Put 10 bags aside\n\n- Send it");
    assert_eq!(steps(&sheet), ["Take the list", "Put 10 bags aside", "Send it", ""]);
    assert_eq!(last, Some(Field::Line(Part::Steps, 2)), "the keyboard is where the pasted words end");
    assert_eq!(bare("10 bags at most"), "10 bags at most", "a number that belongs to the words stays");
}

#[test]
fn a_list_that_is_too_long_keeps_every_word_and_says_so() {
    let mut sheet = SkillSheet::new(1, "bima", Of::New);
    let many: Vec<String> = (1..=14).map(|n| format!("Step {n}")).collect();
    put(&mut sheet, Field::Line(Part::Steps, 0), &many.join("\n"));
    assert_eq!(sheet.fields().steps, many);
    assert!(sheet.too_many(Part::Steps).is_some_and(|why| why.contains("12") && why.contains("14")));
    put(&mut sheet, Field::Name, &"n".repeat(MAX_NAME + 2));
    assert_eq!(sheet.too_long(Field::Name).as_deref(), Some("This is 2 letters too long."));
}

#[test]
fn enter_goes_on_and_makes_a_row_where_there_is_none() {
    let mut sheet = opened();
    assert_eq!(sheet.next(Field::Name), Some(Field::When));
    assert_eq!(sheet.next(Field::When), Some(Field::Line(Part::Steps, 0)));
    assert_eq!(sheet.next(TOTAL), Some(Field::Line(Part::Steps, 2)));
    assert_eq!(steps(&sheet)[2], "", "a new row between two that are taken");
    assert_eq!(sheet.next(TOTAL), Some(Field::Line(Part::Steps, 2)));
    assert_eq!(steps(&sheet).iter().filter(|row| row.is_empty()).count(), 2, "and not a second one");
    assert!(!sheet.filled(), "an empty row is no change");
}

#[test]
fn a_line_is_the_persons_once_they_changed_it() {
    let mut sheet = opened();
    let mine = |sheet: &SkillSheet| -> Vec<bool> { sheet.part(Part::Steps).iter().map(|row| sheet.mine(row)).collect() };
    assert_eq!(mine(&sheet), [false, true, false, false]);
    put(&mut sheet, Field::Line(Part::Steps, 0), "Take the list from the sheet Sales.");
    assert_eq!(mine(&sheet), [true, true, false, false]);
}

#[test]
fn the_hosts_newer_words_never_take_the_place_of_what_is_typed() {
    let mut sheet = opened();
    sheet.heard(host(4, "Put the total on page 2."));
    assert_eq!(steps(&sheet)[1], "Put the total on page 2.", "nothing was typed");

    put(&mut sheet, TOTAL, "Put the total on top, in bold.");
    sheet.heard(host(5, "Put the total at the end."));
    assert_eq!(steps(&sheet)[1], "Put the total on top, in bold.");
    assert!(sheet.newer.is_some());

    sheet.keep_mine();
    assert_eq!(steps(&sheet)[1], "Put the total on top, in bold.");
    assert_eq!(sheet.detail.as_ref().map(|detail| detail.skill.rev), Some(5), "the next save goes over the newest");
    assert!(sheet.newer.is_none() && sheet.filled());

    sheet.heard(host(6, "Put the total on top, in bold."));
    assert!(sheet.newer.is_none() && !sheet.filled(), "the same words are no conflict");
}

#[test]
fn what_was_typed_over_a_deleted_skill_becomes_a_new_one() {
    let mut sheet = opened();
    put(&mut sheet, TOTAL, "Put the total on top, in bold.");
    sheet.went(Was::Skill);
    assert!(sheet.of == Of::New && sheet.was == Some(Was::Skill) && sheet.filled());
    assert_eq!(steps(&sheet)[1], "Put the total on top, in bold.");
}

#[test]
fn what_is_missing_is_named_in_the_order_of_the_fields() {
    let mut sheet = SkillSheet::new(1, "bima", Of::New);
    let field = |sheet: &SkillSheet| sheet.missing("Bima").map(|(field, _)| field);
    assert_eq!(field(&sheet), Some(Field::Name));
    put(&mut sheet, Field::Name, "Monthly invoices");
    assert_eq!(field(&sheet), Some(Field::When));
    put(&mut sheet, Field::When, "The month ends");
    assert_eq!(field(&sheet), Some(Field::Line(Part::Steps, 0)));
    put(&mut sheet, Field::Line(Part::Steps, 0), "Take the list");
    assert_eq!(field(&sheet), None);
    put(&mut sheet, Field::Line(Part::LookOut, 0), &"x".repeat(MAX_LINE + 1));
    assert_eq!(field(&sheet), Some(Field::Line(Part::LookOut, 0)));
}

/// A change that Bima suggested closed, and the skill has none of its new lines.
#[test]
fn the_lines_of_a_suggestion_that_closed_are_not_the_persons() {
    let mut suggested = words("Put the total on top.");
    suggested["steps"][0] = json!({"text": "Take the list from the sheet Sales.", "by": "member"});
    suggested["steps"][2] = json!({"text": "Put the total at the end.", "by": "member"});
    let offer = serde_json::from_value(crate::crew::skill_offer("offer-1", &json!({"text": suggested}))).expect("a suggestion");
    let mut sheet = SkillSheet::offered(1, "bima", &offer);
    put(&mut sheet, Field::Name, "Invoices");
    sheet.over_skill("invoices".into());
    sheet.heard(host(3, "Put the total at the end."));
    let mine: Vec<bool> = sheet.part(Part::Steps).iter().take(3).map(|row| sheet.mine(row)).collect();
    // The third one is the person's line in the skill as it is now.
    assert_eq!((sheet.filled(), mine), (true, vec![false, true, true]));
}
