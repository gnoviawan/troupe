use serde_json::{Value, json};

use super::*;
use crate::crew_activity::{Filter, shown};

const NOW: i64 = 30 * 24 * 3_600_000;
const HOUR: i64 = 3_600_000;

fn with(mut out: Value, fields: &Value) -> Value {
    for (key, field) in fields.as_object().expect("fields") {
        out[key] = field.clone();
    }
    out
}

fn from(turn: &str, ago: i64) -> Value {
    json!({"by": "member", "at": NOW - ago, "chatId": "crew-leo", "turnId": turn})
}

fn note(id: &str, turn: &str, fields: Value) -> CrewRemembered {
    let out = json!({
        "id": id, "rev": 1, "memberId": "leo", "kind": "added", "text": "Pak Budi pays on the 25th", "secret": false,
        "from": from(turn, HOUR), "undone": false, "canUndo": true,
    });
    serde_json::from_value(with(out, &fields)).expect("a note")
}

fn skill(id: &str, turn: &str, fields: Value) -> CrewSkillChange {
    let out = json!({
        "id": id, "rev": 1, "memberId": "bima", "skillId": id, "name": "Monthly invoices", "kind": "learned",
        "added": [], "removed": [], "from": from(turn, HOUR), "undone": false, "canUndo": true,
    });
    serde_json::from_value(with(out, &fields)).expect("a skill")
}

fn noted(changes: &[CrewRemembered]) -> Vec<(String, Vec<String>)> {
    Noted::of(changes).iter().map(|noted| (noted.title("Leo"), noted.about())).collect()
}

fn learned(changes: &[CrewSkillChange], how: &How) -> Vec<(String, Vec<String>)> {
    let each = changes.iter().map(|change| (change, how.clone()));
    Learned::of(each).iter().map(|learned| (learned.title("Bima"), learned.about())).collect()
}

#[test]
fn a_note_says_what_happened_to_it() {
    let one = |fields: Value| noted(&[note("a", "u1", fields)]).remove(0);
    assert_eq!(one(json!({})), ("Leo remembered: “Pak Budi pays on the 25th”".to_owned(), vec![]));
    assert_eq!(one(json!({"kind": "changed"})).0, "Leo changed a note: “Pak Budi pays on the 25th”");
    assert_eq!(one(json!({"kind": "removed"})).0, "Leo forgot: “Pak Budi pays on the 25th”");
    assert_eq!(one(json!({"undone": true})).1, ["Taken back"]);
    let secret = one(json!({"secret": true, "text": null}));
    assert_eq!(secret.0, "Leo remembered: a note that looks like a password");
}

#[test]
fn what_one_answer_changed_is_one_row() {
    let changes = [
        note("a", "u1", json!({})),
        note("b", "u2", json!({"text": "Other"})),
        note("c", "u1", json!({"text": "Post at 10:00"})),
        note("d", "u1", json!({"kind": "changed", "text": "The rent is due on the 5th", "undone": true})),
        note("e", "u1", json!({"memberId": "raka"})),
    ];
    let rows = noted(&changes);
    assert_eq!(rows.len(), 3, "another answer and another teammate have their own");
    assert_eq!(rows[0].0, "Leo remembered 2 things, changed 1");
    assert_eq!(rows[0].1, ["“Pak Budi pays on the 25th”, “Post at 10:00”, “The rent is due on the 5th”", "1 of 3 taken back"]);

    let many: Vec<_> = (0..5).map(|n| note(&n.to_string(), "u1", json!({"text": format!("n{n}")}))).collect();
    assert_eq!(noted(&many), [("Leo remembered 5 things".to_owned(), vec!["“n0”, “n1”, “n2” and 2 more".to_owned()])]);
}

/// The host could not tell which answer it was: only what it found together is together.
#[test]
fn without_an_answer_the_moment_keeps_notes_together() {
    let at = |ago: i64| json!({"from": {"by": "unclear", "at": NOW - ago}});
    let changes = [note("a", "", at(HOUR)), note("b", "", at(HOUR)), note("c", "", at(2 * HOUR))];
    assert_eq!(noted(&changes).len(), 2);
}

#[test]
fn what_a_person_wrote_is_no_news() {
    assert!(noted(&[note("a", "u1", json!({"from": {"by": "user", "at": NOW}}))]).is_empty());
}

#[test]
fn a_skill_says_whom_it_came_from() {
    let new = [skill("a", "u1", json!({}))];
    assert_eq!(learned(&new, &How::Own), [("Bima learned “Monthly invoices”".to_owned(), vec![])]);
    assert_eq!(learned(&new, &How::Yes), [("Bima learned “Monthly invoices”".to_owned(), vec!["You said yes to it".to_owned()])]);
    assert_eq!(learned(&new, &How::Given(Some("Leo".to_owned())))[0].0, "Bima got “Monthly invoices” from Leo");
    assert_eq!(learned(&new, &How::Given(None))[0].0, "Bima got “Monthly invoices” from a past teammate");
    let changed = [skill("a", "u1", json!({"kind": "changed", "undone": true}))];
    assert_eq!(learned(&changed, &How::Own), [("Bima changed the skill “Monthly invoices”".to_owned(), vec!["Taken back".to_owned()])]);
}

#[test]
fn the_skills_of_one_answer_are_one_row_and_given_ones_are_not() {
    let changes = [skill("a", "u1", json!({})), skill("b", "u1", json!({"name": "Check the stock"}))];
    let own = learned(&changes, &How::Own);
    assert_eq!(own, [("Bima learned 2 skills".to_owned(), vec!["“Monthly invoices”, “Check the stock”".to_owned()])]);
    assert_eq!(learned(&changes, &How::Given(None)).len(), 2);
}

fn moved(ago: i64) -> Moved {
    Moved { member: "mia".into(), chat: "crew-mia-2".into(), at: NOW - ago, ai: "ChatGPT".into(), before: Some("Claude".into()) }
}

fn limited(ago: i64) -> Limited {
    Limited { member: "leo".into(), chat: "crew-leo".into(), at: NOW - ago, ai: Some("Claude".into()), on: "Leo goes on at 13:00".into() }
}

#[test]
fn another_ai_and_a_limit_name_the_ai() {
    assert_eq!(moved(0).title("Mia"), "Mia goes on with ChatGPT");
    assert_eq!(moved(0).about("Mia"), "Mia thought with Claude before");
    assert_eq!(Moved { before: None, ..moved(0) }.about("Mia"), "");
    assert_eq!(limited(0).title("Leo"), "Leo stopped: Claude's limit is reached");
    assert_eq!(Limited { ai: None, ..limited(0) }.title("Leo"), "Leo stopped: the AI's limit is reached");
}

#[test]
fn the_rows_of_a_week_stand_newest_first_and_can_be_one_teammates() {
    let old = json!({"from": from("u0", KEEP_MS + 1)});
    let notes = [note("old", "u0", old), note("a", "u1", json!({}))];
    let skills = [skill("s", "u1", json!({"from": from("u1", 3 * HOUR)}))];
    let told = Told {
        noted: Noted::of(&notes),
        learned: Learned::of(skills.iter().map(|change| (change, How::Own))),
        moved: vec![moved(2 * HOUR), moved(KEEP_MS + 1)],
        limited: vec![limited(0)],
    };
    let ids = |member| with_told(Vec::new(), &told, NOW, member).iter().map(Row::id).collect::<Vec<_>>();
    assert_eq!(ids(None), ["crew-leo", "a", "crew-mia-2", "s"]);
    assert_eq!(ids(Some("leo")), ["crew-leo", "a"]);

    let rows = with_told(Vec::new(), &told, NOW, None);
    let failed: Vec<_> = shown(&rows, Filter::Failed).iter().map(Row::id).collect();
    assert_eq!(failed, ["crew-leo"], "only the limit stopped anybody");
    assert!(shown(&rows, Filter::NeedsYou).is_empty() && shown(&rows, Filter::Sent).is_empty());
}
