use serde_json::{Value, json};

use super::*;

fn frame(rows: &[Value]) -> Value {
    json!({"groups": rows, "handoffsRev": 1})
}

fn ended(group: &str, run: &str, at: i64, how: &str) -> Value {
    json!({"groupId": group, "running": 0, "lastAt": at, "routineEnded": {"runId": run, "id": "plan", "name": "Plan", "at": at, "how": how}})
}

fn new(before: &LastRuns, now: &LastRuns) -> Vec<(String, String, How)> {
    now.since(before).map(|(group, run)| (group.to_owned(), run.run_id.clone(), run.how)).collect()
}

#[test]
fn a_run_is_new_once() {
    let first = LastRuns::after(None, &frame(&[ended("shop", "r1", 100, "done")]));
    let same = LastRuns::after(Some(&first), &frame(&[ended("shop", "r1", 100, "done")]));
    assert!(new(&first, &same).is_empty());
    let next = LastRuns::after(Some(&same), &frame(&[ended("shop", "r2", 200, "failed"), ended("books", "r3", 210, "stopped")]));
    let told = [("books".to_owned(), "r3".to_owned(), How::Other), ("shop".to_owned(), "r2".to_owned(), How::Failed)];
    assert_eq!(new(&same, &next), told);
    assert!(new(&next, &next).is_empty());
}

/// A group that keeps to itself has no such row, so its last run comes with the change of that.
#[test]
fn an_old_run_that_was_not_named_before_is_no_news() {
    let quiet = json!({"groupId": "shop", "running": 0, "lastAt": 100});
    let before = LastRuns::after(None, &frame(&[quiet]));
    let now = LastRuns::after(Some(&before), &frame(&[ended("shop", "r1", 100, "done")]));
    assert!(new(&before, &now).is_empty());
    // A deleted group does not make an old run new either.
    let less = LastRuns::after(Some(&now), &frame(&[]));
    let again = LastRuns::after(Some(&less), &frame(&[ended("shop", "r1", 100, "done")]));
    assert!(new(&less, &again).is_empty());
}

#[test]
fn an_older_computer_and_a_newer_word_say_nothing() {
    let none = LastRuns::after(None, &json!({"groups": [{"groupId": "shop", "running": 1}]}));
    assert_eq!(none, LastRuns::default());
    let newer = LastRuns::after(Some(&none), &frame(&[ended("shop", "r1", 5, "postponed")]));
    assert_eq!(new(&none, &newer), [("shop".to_owned(), "r1".to_owned(), How::Other)]);
}
