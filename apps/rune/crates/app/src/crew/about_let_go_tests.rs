use model::crew::CrewMemberView;
use serde_json::{Value, json};

use super::job_line;

/// Noon of 20 December 2026 in Greenwich.
const NOW: i64 = 1_797_768_000_000;
const DAY: i64 = 86_400_000;

fn line(job: &str, hired: Value) -> String {
    let mut leo = json!({"id": "leo", "name": "Leo", "title": job});
    if !hired.is_null() {
        leo["createdAt"] = hired;
    }
    let leo: CrewMemberView = serde_json::from_value(leo).expect("a teammate");
    job_line(&leo, NOW)
}

#[test]
fn letting_go_says_since_when_only_when_that_is_known() {
    let hired = |days: i64| json!(NOW - days * DAY);
    assert_eq!(line("Inbox", hired(10)), "Inbox · on your crew since 10 Dec");
    assert_eq!(line("Inbox", hired(375)), "Inbox · on your crew since 10 Dec 2025");
    assert_eq!(line("", hired(10)), "On your crew since 10 Dec");
    for unknown in [Value::Null, json!(0), json!("soon")] {
        assert_eq!(line("Inbox", unknown.clone()), "Inbox", "{unknown}");
        assert_eq!(line("", unknown.clone()), "", "{unknown}");
    }
}
