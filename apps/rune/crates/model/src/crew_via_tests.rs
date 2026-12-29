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

#[test]
fn a_quote_is_by_itself_and_every_word_stays() {
    let typed = |words: &str| Part::Typed(words.to_owned());
    let quoted = |words: &str| Part::Quoted(words.to_owned());
    assert_eq!(parts("> Forwarded from Rudi:\n> 20 kg\n\nIs this right?"), [quoted("Forwarded from Rudi:\n20 kg"), typed("Is this right?")]);
    assert_eq!(parts("Look:\n\n>20 kg\n>\n>>  10 kg"), [typed("Look:"), quoted("20 kg\n\n>  10 kg")]);
    assert_eq!(parts("20 kg > 10 kg\n\n    yes\n > no"), [typed("20 kg > 10 kg\n\n    yes\n > no")]);
    assert_eq!(parts("\n>\n"), []);
}
