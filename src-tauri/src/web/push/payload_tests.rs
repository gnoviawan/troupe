use super::events::{Event, Kind};
use super::payload::{
    build, encode, encode_bounded, relative_url, Payload, MAX_PAYLOAD_BYTES, PAYLOAD_VERSION,
};

fn sample_event(kind: Kind, chat: Option<&str>, chat_title: Option<&str>) -> Event {
    Event {
        id: "evt-1".to_string(),
        host_id: Some("host-1".to_string()),
        state_dir: None,
        chat: chat.map(str::to_owned),
        chat_title: chat_title.map(str::to_owned),
        kind,
        created: 1_000,
        excluded_device: None,
    }
}

#[test]
fn hide_content_payload_json_matches_literal_strings_without_chat_title() {
    let perm = encode(
        "host-1",
        &sample_event(
            Kind::PermissionNeeded,
            Some("chat-1"),
            Some("Secret /etc/passwd prompt"),
        ),
        true,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(perm).unwrap(),
        r#"{"v":1,"eventId":"evt-1","hostId":"host-1","chatId":"chat-1","kind":"permission-needed","url":"/?chat=chat-1","title":"Troupe","body":"An agent needs you"}"#
    );

    let finished = encode(
        "host-1",
        &sample_event(
            Kind::TurnFinished,
            Some("chat-1"),
            Some("Private repo /home/alice/secret.rs"),
        ),
        true,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(finished).unwrap(),
        r#"{"v":1,"eventId":"evt-1","hostId":"host-1","chatId":"chat-1","kind":"turn-finished","url":"/?chat=chat-1","title":"Troupe","body":"An agent finished"}"#
    );

    let question = encode(
        "host-1",
        &sample_event(Kind::QuestionWaiting, Some("chat-1"), Some("Confidential")),
        true,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(question).unwrap(),
        r#"{"v":1,"eventId":"evt-1","hostId":"host-1","chatId":"chat-1","kind":"question-waiting","url":"/?chat=chat-1","title":"Troupe","body":"An agent needs you"}"#
    );

    let paired = encode(
        "host-1",
        &sample_event(Kind::DevicePaired, Some("ignored"), Some("Ignored title")),
        true,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(paired).unwrap(),
        r#"{"v":1,"eventId":"evt-1","hostId":"host-1","kind":"device-paired","url":"/","title":"Troupe","body":"New device paired"}"#
    );
}

#[test]
fn visible_content_uses_sanitized_chat_title_and_short_kind_body() {
    let encoded = encode(
        "host-1",
        &sample_event(
            Kind::PermissionNeeded,
            Some("chat-9"),
            Some("  Fix\nlogin\tbug  "),
        ),
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(encoded).unwrap(),
        r#"{"v":1,"eventId":"evt-1","hostId":"host-1","chatId":"chat-9","kind":"permission-needed","url":"/?chat=chat-9","title":"Fix login bug","body":"Approval needed"}"#
    );

    let fallback = build(
        "host-1",
        &sample_event(Kind::TurnFinished, Some("chat-9"), Some("   \n\t ")),
        false,
    );
    assert_eq!(fallback.title, "Troupe");
    assert_eq!(fallback.body, "Agent finished");
}

#[test]
fn relative_url_is_always_same_origin_and_percent_encoded() {
    assert_eq!(relative_url(None), "/");
    assert_eq!(relative_url(Some("")), "/");
    assert_eq!(relative_url(Some("chat-123")), "/?chat=chat-123");
    assert_eq!(
        relative_url(Some("https://evil.test/../../?a=1#frag")),
        "/?chat=https%3A%2F%2Fevil.test%2F..%2F..%2F%3Fa%3D1%23frag"
    );
}

#[test]
fn oversized_payload_truncates_title_and_body_to_at_most_3072_bytes() {
    let huge = Payload {
        v: PAYLOAD_VERSION,
        event_id: "evt-big".to_string(),
        host_id: "host-1".to_string(),
        chat_id: Some("chat-1".to_string()),
        kind: Kind::TurnFinished,
        url: "/?chat=chat-1".to_string(),
        title: "🚀".repeat(1200),
        body: "b".repeat(4000),
    };
    let encoded = encode_bounded(huge, MAX_PAYLOAD_BYTES).unwrap();
    assert!(
        encoded.len() <= MAX_PAYLOAD_BYTES,
        "encoded length {} exceeded {}",
        encoded.len(),
        MAX_PAYLOAD_BYTES
    );
    let parsed: Payload = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(parsed.v, 1);
    assert_eq!(parsed.event_id, "evt-big");
    assert_eq!(parsed.host_id, "host-1");
    assert_eq!(parsed.url, "/?chat=chat-1");
    assert!(parsed.title.ends_with('…'));
    assert!(parsed.body.is_empty());

    // Also verify build+encode with an oversized chat title stays <= 3072 and encrypts via p1a.
    let big_event = sample_event(Kind::TurnFinished, Some("chat-1"), Some(&"x".repeat(5000)));
    let bytes = encode("host-1", &big_event, false).unwrap();
    assert!(bytes.len() <= MAX_PAYLOAD_BYTES);

    use p256::elliptic_curve::{sec1::ToSec1Point, Generate};
    let key = p256::SecretKey::generate();
    let pub_bytes = key.public_key().to_sec1_point(false);
    let encrypted = super::crypto::encrypt(&bytes, pub_bytes.as_bytes(), &[7u8; 16]);
    assert!(encrypted.is_ok());
}

#[test]
fn payload_builder_enforces_120_char_title_bound_as_defense_and_preserves_exact_boundary() {
    let exact_120 = format!("  {}   \n", "x".repeat(120));
    let built_exact = build(
        "host-1",
        &sample_event(Kind::TurnFinished, Some("chat-1"), Some(&exact_120)),
        false,
    );
    assert_eq!(built_exact.title, "x".repeat(120));
    assert_eq!(built_exact.title.chars().count(), 120);

    let over_120 = "y".repeat(100 * 1024);
    let built_over = build(
        "host-1",
        &sample_event(Kind::TurnFinished, Some("chat-1"), Some(&over_120)),
        false,
    );
    assert_eq!(built_over.title.chars().count(), 120);
    assert_eq!(built_over.title, format!("{}…", "y".repeat(119)));
}
