use serde_json::json;

use super::*;

const LABEL: &str = "When Fake shop has something new (list_messages), checked every 5m, 08:00 to 20:00 (Asia/Jakarta)";

fn when() -> Value {
    json!({
        "kind": "app_items", "server_id": "fake-shop", "tool": "list_messages", "arguments": [],
        "items": "{{result.messages}}", "key": "{{item.id}}", "every_ms": 300_000,
        "active_hours": {"from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta"},
    })
}

#[test]
fn a_row_says_the_check_in_plain_words() {
    let words = "New in Fake shop, checked every 5 minutes, 08:00 to 20:00";
    assert_eq!(row_words(&when(), LABEL, "Asia/Jakarta").as_deref(), Some(words));
    let elsewhere = format!("{words} (Asia/Jakarta)");
    assert_eq!(row_words(&when(), LABEL, "Europe/Paris").as_deref(), Some(elsewhere.as_str()));
    let mut always = when();
    always["active_hours"] = Value::Null;
    always["every_ms"] = json!(3_600_000);
    assert_eq!(row_words(&always, LABEL, "").as_deref(), Some("New in Fake shop, checked every hour"));
    assert_eq!(tool_words(&when(), LABEL).as_deref(), Some("List messages"));
}

#[test]
fn a_label_in_other_words_is_left_to_the_host() {
    assert_eq!(row_words(&when(), "Within 10 minutes", ""), None);
    assert_eq!(row_words(&json!({"kind": "app_items"}), LABEL, ""), None);
    assert_eq!(tool_words(&when(), "Within 10 minutes"), None, "the host's own words say what they say");
}

#[test]
fn an_app_may_be_called_almost_anything() {
    let label = "When When X has something new (y) has something new (list_messages), checked every 5m";
    assert_eq!(app_name(&when(), label), Some("When X has something new (y)"));
}

#[test]
fn spans_read_as_a_person_says_them() {
    let every: Vec<String> = CADENCES.iter().map(|ms| every_words(*ms)).collect();
    assert_eq!(
        every,
        ["5 minutes", "10 minutes", "15 minutes", "30 minutes", "1 hour", "3 hours", "6 hours", "12 hours", "24 hours"]
    );
    assert_eq!(often_words(60 * 60_000), "every hour");
    assert_eq!(often_words(24 * 3_600_000), "once a day");
    assert_eq!(often_words(3 * 3_600_000), "every 3 hours");
    assert_eq!(often_words(420_000), "every 7 minutes");
    assert_eq!(every_words(330_000), "330 seconds");
}
