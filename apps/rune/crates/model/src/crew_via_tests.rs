use serde_json::json;

use super::*;

fn message(via: &Value) -> ChatMessage {
    let row = json!({"id": "turn:t1", "role": "user", "blocks": [], "streaming": false, "timestamp": 1.0, "via": via});
    serde_json::from_value(row).expect("a message")
}

#[test]
fn only_a_messenger_this_app_knows_has_words() {
    assert_eq!(of(&message(&json!("telegram"))), Some("from Telegram"));
    for via in [json!("pigeon"), json!(""), json!("Telegram "), json!(7), json!({"kind": "telegram"}), Value::Null] {
        assert_eq!(of(&message(&via)), None, "{via}");
    }
    assert_eq!(words(None), None);
}

#[test]
fn what_is_no_word_is_not_kept() {
    let mut rest = Object::new();
    for via in [None, Some(Value::Null), Some(json!(["telegram"]))] {
        keep(&mut rest, via);
        assert!(rest.is_empty());
    }
    keep(&mut rest, Some(json!("telegram")));
    assert_eq!(rest["via"], "telegram");
}
