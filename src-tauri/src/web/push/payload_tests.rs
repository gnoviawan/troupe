use serde_json::json;

use super::events::{Event, Kind, PermissionDetails};
use super::payload::{
    build, encode, encode_bounded, encode_with_answer, relative_url, Payload, MAX_PAYLOAD_BYTES, PAYLOAD_VERSION,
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
        permission: None,
        end: None,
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
fn a_turn_push_says_how_the_turn_ended_and_other_pushes_do_not() {
    let push = |name: &str, payload: serde_json::Value| {
        let event = super::events::agent_event(Some("chat-1"), name, &payload, None).unwrap();
        String::from_utf8(encode("host-1", &event, true).unwrap()).unwrap()
    };
    let turn = |payload| push(crate::acp::events::EVENT_PROMPT_COMPLETE, payload);
    let done = r#"{"v":1,"eventId":"t1","hostId":"host-1","chatId":"chat-1","kind":"turn-finished","end":"done","url":"/?chat=chat-1","title":"Troupe","body":"An agent finished"}"#;
    let failed = r#"{"v":1,"eventId":"t1","hostId":"host-1","chatId":"chat-1","kind":"turn-finished","end":"failed","url":"/?chat=chat-1","title":"Troupe","body":"An agent finished"}"#;
    let limit = r#"{"v":1,"eventId":"t1","hostId":"host-1","chatId":"chat-1","kind":"turn-finished","end":"limit","url":"/?chat=chat-1","title":"Troupe","body":"An agent finished"}"#;
    for stop_reason in ["end_turn", "max_tokens", "refusal"] {
        assert_eq!(turn(json!({"turnId": "t1", "stopReason": stop_reason})), done);
    }
    for stop_reason in ["error", "timeout", "crashed"] {
        assert_eq!(turn(json!({"turnId": "t1", "stopReason": stop_reason})), failed);
    }
    let error = |code: &str| json!({"turnId": "t1", "stopReason": "error", "error": {"message": "no", "providerCode": code}});
    assert_eq!(turn(error("provider_request_rejected")), failed);
    assert_eq!(turn(error("provider_quota_exceeded")), limit);
    assert_eq!(turn(error("provider_session_limit")), limit);
    assert_eq!(
        push(crate::acp::events::EVENT_PERMISSION_REQUEST, json!({"requestId": "p1"})),
        r#"{"v":1,"eventId":"p1","hostId":"host-1","chatId":"chat-1","kind":"permission-needed","url":"/?chat=chat-1","title":"Troupe","body":"An agent needs you"}"#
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
        end: None,
        url: "/?chat=chat-1".to_string(),
        title: "🚀".repeat(1200),
        body: "b".repeat(4000),
        actions: None,
        answer_token: None,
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

#[test]
fn a_change_request_notification_names_the_device_unless_content_is_hidden() {
    let event = sample_event(Kind::DeviceChangesRequested, Some("ignored"), Some("Pixel  8"));
    let visible = build("host-1", &event, false);
    assert_eq!(visible.title, "Troupe");
    assert_eq!(visible.body, "Pixel 8 wants to make changes");
    assert_eq!(visible.chat_id, None);
    assert_eq!(visible.url, "/");
    let hidden = build("host-1", &event, true);
    assert_eq!(hidden.body, "A device wants to make changes");
    assert_eq!(
        serde_json::to_value(&hidden).unwrap()["kind"],
        "device-changes-requested"
    );
    let unnamed = build("host-1", &sample_event(Kind::DeviceChangesRequested, None, None), false);
    assert_eq!(unnamed.body, "A device wants to make changes");
}

fn permission_event(tool_title: Option<&str>) -> Event {
    Event {
        permission: Some(PermissionDetails {
            tool_title: tool_title.map(str::to_owned),
            is_as_written: true,
            allow_once: Some("allow-1".to_string()),
            reject_once: Some("reject-1".to_string()),
            look_first: None,
        }),
        ..sample_event(Kind::PermissionNeeded, Some("chat-1"), Some("Chat title"))
    }
}

#[test]
fn permission_payload_carries_fixed_actions_answer_token_and_tool_title() {
    let encoded = encode_with_answer(
        "host-1",
        &permission_event(Some("Run tests")),
        false,
        |_| Some("answer-token".to_string()),
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(encoded).unwrap(),
        r#"{"v":1,"eventId":"evt-1","hostId":"host-1","chatId":"chat-1","kind":"permission-needed","url":"/?chat=chat-1","title":"Chat title","body":"Approval needed: Run tests","actions":[{"action":"approve","title":"Approve"},{"action":"reject","title":"Reject"}],"answerToken":"answer-token"}"#
    );

    let without = encode_with_answer("host-1", &permission_event(Some("Run tests")), false, |_| None).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&without).unwrap();
    assert!(json.get("actions").is_none());
    assert!(json.get("answerToken").is_none());
}

#[test]
fn hide_content_offers_reject_only_and_hides_tool_and_chat_content() {
    let encoded = encode_with_answer(
        "host-1",
        &permission_event(Some("secret tool title")),
        true,
        |_| Some("answer-token".to_string()),
    )
    .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(json["title"], "Troupe");
    assert_eq!(json["body"], "An agent needs you");
    assert_eq!(json["actions"].as_array().unwrap().len(), 1);
    assert_eq!(json["actions"][0]["action"], "reject");
    assert_eq!(json["answerToken"], "answer-token");
    let text = String::from_utf8(encoded).unwrap();
    assert!(!text.contains("secret tool title"));
    assert!(!text.contains("Chat title"));
}

#[test]
fn a_payload_with_actions_stays_within_the_3072_byte_cap() {
    let tool = "tool".repeat(2_000);
    let mut event = permission_event(Some(tool.as_str()));
    event.chat_title = Some("x".repeat(5_000));
    let encoded = encode_with_answer(
        "host-1",
        &event,
        false,
        |_| Some("answer-token".to_string()),
    )
    .unwrap();
    assert!(encoded.len() <= MAX_PAYLOAD_BYTES, "{}", encoded.len());
    let json: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(json["answerToken"], "answer-token");
}

#[test]
fn an_answer_token_too_large_for_the_cap_degrades_to_a_plain_notification() {
    let encoded = encode_with_answer(
        "host-1",
        &permission_event(Some("Run tests")),
        false,
        |_| Some("a".repeat(4_000)),
    )
    .unwrap();
    assert!(encoded.len() <= MAX_PAYLOAD_BYTES, "{}", encoded.len());
    let json: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(json["body"], "Approval needed: Run tests");
    assert!(json.get("actions").is_none());
    assert!(json.get("answerToken").is_none());
}

#[test]
fn approve_needs_the_whole_tool_title_on_show_and_its_own_token() {
    let mint = |approve: bool| Some(if approve { "a".repeat(2_900) } else { "reject-token".to_string() });
    let actions = |event: &Event, hide: bool| {
        let encoded = encode_with_answer("host-1", event, hide, mint).unwrap();
        assert!(encoded.len() <= MAX_PAYLOAD_BYTES);
        serde_json::from_slice::<serde_json::Value>(&encoded).unwrap()
    };
    // The approving token would push the tool title out of the 3 KB cap.
    let crowded = actions(&permission_event(Some("Run tests")), false);
    assert_eq!(crowded["body"], "Approval needed: Run tests");
    // The request names no tool, and the user hid the content.
    let unnamed = actions(&permission_event(None), false);
    let hidden = actions(&permission_event(Some("Run tests")), true);
    // The title was cut to its length limit before it reached the payload.
    let long = super::payload::sanitize_title(&format!("echo {} && rm -rf ~", "a".repeat(120))).unwrap();
    let small = |approve: bool| Some(if approve { "approve-token" } else { "reject-token" }.to_string());
    let encoded = encode_with_answer("host-1", &permission_event(Some(&long)), false, small).unwrap();
    let cut = serde_json::from_slice::<serde_json::Value>(&encoded).unwrap();
    for payload in [crowded, unnamed, hidden, cut] {
        assert_eq!(payload["actions"], serde_json::json!([{"action": "reject", "title": "Reject"}]));
        assert_eq!(payload["answerToken"], "reject-token", "a Reject-only push never carries the approving token");
    }
}

#[test]
fn a_request_that_needs_a_screen_can_only_be_rejected() {
    let mut event = permission_event(Some("Send email"));
    let look_first = "Mia wants to send something. Check who gets it.";
    if let Some(permission) = event.permission.as_mut() {
        permission.look_first = Some(look_first.to_string());
    }
    for (hides, body) in [(false, look_first), (true, "An agent needs you")] {
        let minted = std::cell::RefCell::new(Vec::new());
        let mint = |approve: bool| {
            minted.borrow_mut().push(approve);
            Some("token".to_string())
        };
        let encoded = encode_with_answer("host-1", &event, hides, mint).unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(payload["body"], body);
        let reject = serde_json::json!([{"action": "reject", "title": "Reject"}]);
        assert_eq!(payload["actions"], reject);
        assert_eq!(*minted.borrow(), [false]);
    }
}
