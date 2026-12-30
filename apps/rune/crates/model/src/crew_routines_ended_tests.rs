use serde_json::{Value, json};

use super::*;

fn frame(rows: &[Value]) -> Value {
    json!({"groups": rows, "handoffsRev": 1})
}

/// Nobody keeps to itself.
fn after(before: Option<&LastRuns>, rows: &[Value]) -> LastRuns {
    LastRuns::after(before, &frame(rows), |_| false)
}

fn ended(group: &str, run: &str, at: i64, how: &str) -> Value {
    json!({"groupId": group, "running": 0, "lastAt": at, "routineEnded": {"runId": run, "id": "plan", "name": "Plan", "at": at, "how": how}})
}

fn new(before: &LastRuns, now: &LastRuns) -> Vec<(String, String, How)> {
    now.since(before).map(|(group, run)| (group.to_owned(), run.run_id.clone(), run.how)).collect()
}

#[test]
fn a_run_is_new_once() {
    let first = after(None, &[ended("shop", "r1", 100, "done")]);
    let same = after(Some(&first), &[ended("shop", "r1", 100, "done"), json!({"groupId": "books"})]);
    assert!(new(&first, &same).is_empty());
    let next = after(Some(&same), &[ended("shop", "r2", 200, "failed"), ended("books", "r3", 210, "stopped")]);
    let told = [("books".to_owned(), "r3".to_owned(), How::Other), ("shop".to_owned(), "r2".to_owned(), How::Failed)];
    assert_eq!(new(&same, &next), told);
    assert!(new(&next, &next).is_empty());
}

/// A group that keeps to itself has no such row, so its last run comes with the change of that.
#[test]
fn an_old_run_that_was_not_named_before_is_no_news() {
    let quiet = json!({"groupId": "shop", "running": 0, "lastAt": 100});
    let before = LastRuns::after(None, &frame(std::slice::from_ref(&quiet)), |group| group == "shop");
    let now = after(Some(&before), &[ended("shop", "r1", 100, "done")]);
    assert!(new(&before, &now).is_empty());
    // It keeps to itself for a while, and a deleted group does not make an old run new either.
    for rows in [vec![quiet.clone()], vec![]] {
        let less = after(Some(&now), &rows);
        let again = after(Some(&less), &[ended("shop", "r1", 100, "done")]);
        assert!(new(&less, &again).is_empty());
    }
    // The first run of a group that has told of its routines all along.
    let open = after(None, &[quiet]);
    let first = after(Some(&open), &[ended("shop", "r1", 100, "done")]);
    assert_eq!(new(&open, &first).len(), 1);
}

#[test]
fn a_clock_that_was_set_back_hides_no_run() {
    let before = after(None, &[ended("shop", "r1", 9_000, "done"), ended("books", "r2", 9_500, "done")]);
    let now = after(Some(&before), &[ended("shop", "r3", 1_000, "done"), ended("books", "r2", 9_500, "done")]);
    assert_eq!(new(&before, &now), [("shop".to_owned(), "r3".to_owned(), How::Done)]);
}

#[test]
fn an_older_computer_and_a_newer_word_say_nothing() {
    let none = after(None, &[json!({"groupId": "shop", "running": 1})]);
    assert!(new(&LastRuns::default(), &none).is_empty() && new(&none, &none).is_empty());
    let newer = after(Some(&none), &[ended("shop", "r1", 5, "postponed")]);
    assert_eq!(new(&none, &newer), [("shop".to_owned(), "r1".to_owned(), How::Other)]);
}

#[test]
fn a_failed_run_names_why_where_the_computer_does() {
    let told = |fields: Value| {
        let mut row = ended("shop", "r1", 5, "failed");
        row["routineEnded"].as_object_mut().expect("a run").extend(fields.as_object().expect("fields").clone());
        let before = after(None, &[json!({"groupId": "shop"})]);
        let now = after(Some(&before), &[row]);
        now.since(&before).map(|(_, run)| (run.reason.clone(), run.times)).collect::<Vec<_>>()
    };
    assert_eq!(told(json!({"reason": "went_in_circles", "times": 5})), [(Some("went_in_circles".to_owned()), Some(5))]);
    assert_eq!(told(json!({})), [(None, None)], "an older computer");
    assert_eq!(told(json!({"reason": 7, "times": "five"})), [(None, None)], "a newer one's run is still told");
}
