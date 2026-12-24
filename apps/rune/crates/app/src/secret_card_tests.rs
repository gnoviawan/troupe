use super::*;
use client::ws::Command;
#[test]
fn answer_bypasses_model_and_clears_ui_value() {
    let mut s = crate::tests::showing_alpha();
    s.session.chat.secret_cards.insert(
        "id".into(),
        Form {
            edit: TextEdit::new("private-value").secure(),
            ..Form::default()
        },
    );
    s.submit_secret("id", "chat", false);
    assert!(s.session.chat.secret_cards["id"].edit.text.is_empty());
    assert!(s.session.chat.secret_cards["id"].busy);
    let payload = s
        .session.sync
        .sent
        .iter()
        .find_map(|c| match c {
            Command::RawCall { kind, payload, .. } if kind == "answer_secret" => Some(payload),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        payload,
        &json!({"questionId":"id", "sessionId":"chat", "value":"private-value"})
    );
    s.credential_card_replied(
        "id",
        Err(WsError {
            code: "failed".into(),
            message: "private detail".into(),
            details: None,
        }),
    );
    assert_eq!(
        s.session.chat.secret_cards["id"].error,
        "Could not save credential. Try again."
    );
    assert!(!s.session.chat.secret_cards["id"].busy);
}
#[test]
fn cancel_sends_null_and_short_value_stays_local() {
    let mut s = crate::tests::showing_alpha();
    s.session.chat.secret_cards.insert(
        "id".into(),
        Form {
            edit: TextEdit::new("abc").secure(),
            ..Form::default()
        },
    );
    s.submit_secret("id", "chat", false);
    assert_eq!(
        s.session.chat.secret_cards["id"].error,
        "Credential requires at least 4 characters."
    );
    assert_eq!(s.session.chat.secret_cards["id"].edit.text, "abc");
    let before = s.session.sync.sent.len();
    s.submit_secret("id", "chat", true);
    assert!(s.session.chat.secret_cards["id"].edit.text.is_empty());
    assert_eq!(s.session.sync.sent.len(), before + 1);
    assert!(
        matches!(s.session.sync.sent.last(), Some(Command::RawCall { kind, payload, .. }) if kind == "answer_secret" && payload["value"].is_null())
    );
}
