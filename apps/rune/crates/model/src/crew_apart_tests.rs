use serde_json::{Value, json};

use super::*;

const CHAT: &str = "bima-teammates";
/// Days of 100, and it is day 10.
fn day(at: i64) -> i64 {
    at.div_euclid(100) - 10
}

fn turn(id: &str, from: &str, at: i64, fields: &Value) -> Turn {
    let mut row = json!({
        "id": id, "memberId": "bima", "memberName": "Bima", "fromMemberName": from,
        "cause": "handoff", "state": "done", "chatId": CHAT, "createdAt": at,
    });
    for (key, field) in fields.as_object().expect("fields") {
        row[key] = field.clone();
    }
    serde_json::from_value(row).expect("a turn")
}

fn idea(id: &str, at: i64, fields: &Value) -> CrewIdea {
    let mut row = json!({
        "id": id, "memberId": "bima", "title": "Count the stock", "text": "Count the stock",
        "state": "started", "answeredAt": at, "chatId": CHAT, "byMember": true,
    });
    for (key, field) in fields.as_object().expect("fields") {
        row[key] = field.clone();
    }
    serde_json::from_value(row).expect("an idea")
}

fn said(turns: &[Turn], ideas: &[CrewIdea]) -> Option<String> {
    let did = Did::in_chat(CHAT, turns.iter(), ideas.iter(), day)?;
    Some(did.words("Bima", (day(did.at) != 0).then_some("before")))
}

#[test]
fn it_says_who_asked_and_how_much_on_the_last_day() {
    let none = json!({});
    let mut turns = vec![turn("a", "Nina", 1001, &none)];
    assert_eq!(said(&turns, &[]).as_deref(), Some("Nina asked for 1 thing today"));
    turns.push(turn("b", "Nina", 1002, &none));
    turns.push(turn("old", "Leo", 950, &none));
    assert_eq!(said(&turns, &[]).as_deref(), Some("Nina asked for 2 things today"));
    turns.push(turn("c", "Raka", 1003, &none));
    assert_eq!(said(&turns, &[]).as_deref(), Some("Raka and Nina asked for 3 things today"));
    turns.push(turn("d", "Mia", 1004, &none));
    assert_eq!(said(&turns, &[]).as_deref(), Some("3 teammates asked for 4 things today"));
}

#[test]
fn it_counts_only_what_was_asked_in_this_chat() {
    let turns = [
        turn("a", "Nina", 1001, &json!({})),
        turn("again", "Nina", 1002, &json!({"retryOf": "a"})),
        turn("refused", "Raka", 1003, &json!({"state": "refused"})),
        turn("answers", "Raka", 1004, &json!({"cause": "replies"})),
        turn("before the update", "Raka", 1005, &json!({"chatId": "crew-bima"})),
        turn("not begun", "Raka", 1006, &json!({"chatId": null, "state": "queued"})),
    ];
    assert_eq!(said(&turns, &[]).as_deref(), Some("Nina asked for 1 thing today"));
}

#[test]
fn it_says_the_ideas_a_teammate_began_unasked() {
    let ideas = [
        idea("a", 1001, &json!({})),
        idea("the person's", 1002, &json!({"byMember": false})),
        idea("in their own chat", 1003, &json!({"chatId": "crew-bima"})),
        idea("put away", 1004, &json!({"state": "dismissed"})),
    ];
    assert_eq!(said(&[], &ideas).as_deref(), Some("1 idea of Bima's"));
    let turns = [turn("a", "Nina", 1001, &json!({}))];
    assert_eq!(said(&turns, &ideas).as_deref(), Some("Nina asked for 1 thing today and 1 idea of Bima's"));
}

#[test]
fn a_week_later_it_is_no_news() {
    let none = json!({});
    assert_eq!(said(&[turn("a", "Nina", 400, &none)], &[]).as_deref(), Some("Nina asked for 1 thing before"));
    assert_eq!(said(&[], &[idea("a", 950, &none), idea("b", 951, &none)]).as_deref(), Some("2 ideas of Bima's before"));
    assert_eq!(said(&[turn("a", "Nina", 399, &none)], &[]), None);
    assert_eq!(said(&[], &[]), None);
}

#[test]
fn an_older_host_does_not_say_who_began_an_idea() {
    let mut row = json!({"id": "a", "memberId": "bima", "title": "t", "text": "t", "state": "started"});
    let read = |row: &Value| serde_json::from_value::<CrewIdea>(row.clone()).expect("an idea").by_member;
    assert!(!read(&row));
    row["byMember"] = json!(true);
    assert!(read(&row));
}
