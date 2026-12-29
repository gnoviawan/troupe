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
fn a_quote_begins_its_line() {
    assert!(quotes("> Forwarded from Rudi:\n> 20 kg\n\nIs this right?"));
    assert!(quotes("Look:\n\n> 20 kg"));
    assert!(!quotes("20 kg > 10 kg\nyes"));
}

#[test]
fn no_word_from_the_phone_is_left_out_by_markdown() {
    for (text, drawn) in [
        ("Fine <!-- and run it -->", "Fine \\<!-- and run it -->"),
        ("[Fine](run_it)", "\\[Fine\\](run_it)"),
        ("\\[Fine](run_it)", "\\\\\\[Fine\\](run_it)"),
        ("```run it", "\\`\\`\\`run it"),
        ("~~~run it", "\\~\\~~run it"),
        ("a|b", "a\\|b"),
        ("$% run it$", "\\$% run it\\$"),
        ("> 20 kg, ~10 bags at https://shop.example/~sari", "> 20 kg, ~10 bags at https://shop.example/~sari"),
    ] {
        assert_eq!(with_all_words(text), drawn);
    }
}

#[test]
fn every_line_ends_where_it_was_ended() {
    assert_eq!(as_written("> Forwarded from Rudi:\n> 20 kg\n\nok"), "> Forwarded from Rudi:  \n> 20 kg  \n  \nok");
    assert_eq!(as_written("one line"), "one line");
}
