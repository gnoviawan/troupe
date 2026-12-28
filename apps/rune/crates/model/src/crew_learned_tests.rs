use serde_json::{Value, json};
use troupe_protocol::ws::{CrewSkillChange, CrewSkillOffer};

use super::{is_told, line_words, more, offered_words};

const TOP: &str = "Put the total on top.";
const END: &str = "Put the total at the end.";

fn change(fields: Value) -> CrewSkillChange {
    let mut out = json!({
        "id": "s1", "rev": 1, "memberId": "bima", "skillId": "invoices", "name": "Monthly invoices", "kind": "changed",
        "added": [], "removed": [], "from": {"by": "member", "at": 1, "chatId": "chat", "turnId": "t1"}, "undone": false, "canUndo": true,
    });
    out.as_object_mut().expect("a change").extend(fields.as_object().expect("fields").clone());
    serde_json::from_value(out).expect("a change")
}

#[test]
fn a_new_skill_says_its_name_and_opens_all_its_lines() {
    let learned = change(json!({"kind": "learned", "added": ["Take the list.", TOP], "because": "the total has to be on top"}));
    assert_eq!(line_words(&learned, false), "Learned: “Monthly invoices”");
    assert_eq!(line_words(&learned, true), "Learned again: “Monthly invoices”");
    let opened = more(&learned);
    assert_eq!(opened.lines, ["Take the list.", TOP]);
    assert_eq!(opened.because.as_deref(), Some("Because you wrote: “the total has to be on top”"));
}

#[test]
fn a_change_of_one_line_says_that_line_once() {
    let changed = change(json!({"added": [TOP], "removed": [END]}));
    assert_eq!(line_words(&changed, false), "Changed “Monthly invoices”: “Put the total on top.”");
    let opened = more(&changed);
    assert!(opened.lines.is_empty(), "the line has it already");
    assert_eq!(opened.went, ["It was “Put the total at the end.”"]);
    assert!(more(&change(json!({"added": [TOP]}))).is_empty());
}

#[test]
fn a_line_that_is_cut_is_whole_where_it_opens() {
    let long = "Put the total ".repeat(12);
    for changed in [json!({"added": [long]}), json!({"removed": [long]})] {
        let changed = change(changed);
        assert!(line_words(&changed, false).ends_with("…”"));
        let opened = more(&changed);
        assert!(opened.lines.iter().chain(&opened.went).any(|line| line.contains(&long)));
    }
}

#[test]
fn a_change_of_several_lines_counts_them() {
    let changed = change(json!({"added": ["One.", "Two."], "removed": ["Three.", "Four.", "Five."]}));
    assert_eq!(line_words(&changed, false), "Changed 3 lines of “Monthly invoices”");
    let opened = more(&changed);
    assert_eq!(opened.lines, ["One.", "Two."]);
    assert_eq!(opened.went, ["Gone: “Three.”", "Gone: “Four.”", "Gone: “Five.”"]);
}

#[test]
fn a_line_that_only_went_and_a_change_without_lines_have_words_too() {
    let gone = change(json!({"removed": [END]}));
    assert_eq!(line_words(&gone, false), "Changed “Monthly invoices”: took out “Put the total at the end.”");
    assert!(more(&gone).is_empty());
    assert_eq!(line_words(&change(json!({})), false), "Changed “Monthly invoices”");
}

#[test]
fn what_was_taken_back_opens_nothing() {
    for (kind, words) in [("learned", "Taken back: “Monthly invoices”"), ("changed", "Changed back: “Monthly invoices”")] {
        let back = change(json!({"kind": kind, "added": [TOP], "because": "put it on top", "undone": true}));
        assert_eq!(line_words(&back, false), words);
        assert!(more(&back).is_empty());
    }
}

#[test]
fn only_what_was_learned_or_changed_is_told() {
    assert!(is_told(&change(json!({}))) && is_told(&change(json!({"kind": "learned"}))));
    assert!(!is_told(&change(json!({"kind": "deleted"}))) && !is_told(&change(json!({"kind": "merged"}))));
}

#[test]
fn a_suggested_change_says_what_would_be_different() {
    let offer = |skill: Value, added: &[&str], removed: &[&str]| -> CrewSkillOffer {
        let text = json!({"name": "Monthly invoices", "when": "The month ends", "steps": [], "lookOut": []});
        let from = json!({"by": "member", "at": 1});
        let offer = json!({
            "id": "o1", "skillId": skill, "text": text, "added": added, "removed": removed, "why": "yourLine", "from": from, "state": "open",
        });
        serde_json::from_value(offer).expect("a suggestion")
    };
    let words = |added: &[&str], removed: &[&str]| offered_words(&offer(json!("invoices"), added, removed));
    assert_eq!(words(&["B."], &["A."]).as_deref(), Some("“A.” becomes “B.”"));
    assert_eq!(words(&["B."], &[]).as_deref(), Some("New: “B.”"));
    assert_eq!(words(&[], &["A."]).as_deref(), Some("Goes: “A.”"));
    assert_eq!(words(&["B.", "C."], &["A."]).as_deref(), Some("2 lines would be different"));
    assert_eq!(words(&[], &[]), None);
    assert_eq!(offered_words(&offer(Value::Null, &["B."], &[])), None, "a new skill has only new lines");
}
