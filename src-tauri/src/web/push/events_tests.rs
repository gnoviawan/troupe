use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::json;

use super::events::{self, Event, Kind, Listener};
use crate::acp::events::{
    EVENT_MESSAGE_CHUNK, EVENT_PERMISSION_REQUEST, EVENT_PROMPT_COMPLETE, EVENT_QUESTION_REQUEST,
};
use crate::web::auth::principal::RemoteAuth;
use crate::web::auth::registry::{Access, Approval, Device, DeviceOrigin};
use crate::web::sink::{fan_out, AcpEvent, EventSink};

struct CaptureSink;
impl EventSink for CaptureSink {
    fn emit(&self, _event: &AcpEvent) {}
}

struct CaptureListener {
    events: Mutex<Vec<Event>>,
    revoked: Mutex<Vec<(String, String)>>,
}

impl CaptureListener {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(Vec::new()),
            revoked: Mutex::new(Vec::new()),
        })
    }
}

impl Listener for CaptureListener {
    fn event(&self, event: Event) {
        self.events.lock().push(event);
    }

    fn device_revoked(&self, host_id: &str, device_id: &str) {
        self.revoked
            .lock()
            .push((host_id.to_string(), device_id.to_string()));
    }
}

#[test]
fn agent_event_maps_three_kinds_and_reuses_ids() {
    let finished = events::agent_event(
        Some("chat-1"),
        EVENT_PROMPT_COMPLETE,
        &json!({ "stopReason": "end_turn", "turnId": "turn-42" }),
        Some("Fix bug".to_string()),
    )
    .expect("turn finished event");
    assert_eq!(finished.kind, Kind::TurnFinished);
    assert_eq!(finished.id, "turn-42");
    assert_eq!(finished.chat.as_deref(), Some("chat-1"));
    assert_eq!(finished.chat_title.as_deref(), Some("Fix bug"));
    assert_eq!(finished.excluded_device, None);

    let cancelled = events::agent_event(
        Some("chat-1"),
        EVENT_PROMPT_COMPLETE,
        &json!({ "stopReason": "cancelled", "turnId": "turn-43" }),
        None,
    );
    assert_eq!(cancelled, None);

    let missing_stop = events::agent_event(
        Some("chat-1"),
        EVENT_PROMPT_COMPLETE,
        &json!({ "turnId": "turn-44" }),
        None,
    );
    assert_eq!(missing_stop, None);

    let perm = events::agent_event(
        Some("chat-2"),
        EVENT_PERMISSION_REQUEST,
        &json!({ "requestId": "perm-99" }),
        None,
    )
    .expect("permission event");
    assert_eq!(perm.kind, Kind::PermissionNeeded);
    assert_eq!(perm.id, "perm-99");
    assert_eq!(perm.chat.as_deref(), Some("chat-2"));

    let question = events::agent_event(
        Some("chat-3"),
        EVENT_QUESTION_REQUEST,
        &json!({ "questionId": "q-77" }),
        None,
    )
    .expect("question event");
    assert_eq!(question.kind, Kind::QuestionWaiting);
    assert_eq!(question.id, "q-77");
    assert_eq!(question.chat.as_deref(), Some("chat-3"));

    let ignored = events::agent_event(Some("chat-1"), EVENT_MESSAGE_CHUNK, &json!({}), None);
    assert_eq!(ignored, None);
}

#[test]
fn agent_event_generates_id_when_correlation_id_missing_or_empty() {
    let event = events::agent_event(
        Some("chat-1"),
        EVENT_PROMPT_COMPLETE,
        &json!({ "stopReason": "end_turn", "turnId": "" }),
        None,
    )
    .expect("turn finished");
    assert!(!event.id.is_empty());
    assert_eq!(event.kind, Kind::TurnFinished);
}

#[test]
fn fan_out_and_pairing_publish_to_registered_listener() {
    let listener = CaptureListener::new();
    let dyn_listener: Arc<dyn Listener> = listener.clone();
    events::register(&dyn_listener);

    let sinks: Vec<Arc<dyn EventSink>> = vec![Arc::new(CaptureSink)];
    let unique_turn = format!("turn-{}", uuid::Uuid::new_v4());
    let unique_perm = format!("perm-{}", uuid::Uuid::new_v4());
    let unique_q = format!("q-{}", uuid::Uuid::new_v4());

    fan_out(
        &sinks,
        Some("chat-a"),
        EVENT_PROMPT_COMPLETE,
        &json!({ "stopReason": "end_turn", "turnId": unique_turn }),
    );
    fan_out(
        &sinks,
        Some("chat-a"),
        EVENT_PERMISSION_REQUEST,
        &json!({ "requestId": unique_perm }),
    );
    fan_out(
        &sinks,
        Some("chat-a"),
        EVENT_QUESTION_REQUEST,
        &json!({ "questionId": unique_q }),
    );

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let device = Device {
        id: format!("dev-{}", uuid::Uuid::new_v4()),
        name: "New Phone".to_string(),
        platform: "ios".to_string(),
        first_seen: 1,
        last_seen: 1,
        access: Access::ViewOnly,
        approval: Approval::Pending,
        public_spki: "pub".to_string(),
        credential_hash: "hash".to_string(),
        revoked: false,
        can_approve: None,
        approval_code_hash: None,
        origin: DeviceOrigin::Paired,
        legacy_device_id: None,
    };
    auth.registry.write().upsert(dir.path(), device.clone()).unwrap();
    auth.emit_device_paired(&device, Some("123456".to_string()), false);
    auth.revoke(&device.id).unwrap();

    let captured = listener.events.lock().clone();
    assert!(captured
        .iter()
        .any(|e| e.kind == Kind::TurnFinished && e.id == unique_turn && e.chat.as_deref() == Some("chat-a")));
    assert!(captured
        .iter()
        .any(|e| e.kind == Kind::PermissionNeeded && e.id == unique_perm && e.chat.as_deref() == Some("chat-a")));
    assert!(captured
        .iter()
        .any(|e| e.kind == Kind::QuestionWaiting && e.id == unique_q && e.chat.as_deref() == Some("chat-a")));
    assert!(captured.iter().any(|e| {
        e.kind == Kind::DevicePaired
            && e.id == format!("device-paired:{}", device.id)
            && e.host_id.as_deref() == Some(auth.host().id.as_str())
            && e.excluded_device.as_deref() == Some(device.id.as_str())
    }));

    let revoked = listener.revoked.lock().clone();
    assert!(revoked
        .iter()
        .any(|(host, dev)| host == &auth.host().id && dev == &device.id));
}

/// What a member does for a group is told in the group.
#[test]
fn a_members_chat_for_a_group_pushes_only_what_waits_for_the_user() {
    let chat = "chat-push-raka";
    crate::crew::place::test_place_chat("push-raka", chat);
    let listener = CaptureListener::new();
    let dyn_listener: Arc<dyn Listener> = listener.clone();
    events::register(&dyn_listener);

    let sinks: Vec<Arc<dyn EventSink>> = vec![Arc::new(CaptureSink)];
    let finished = json!({ "stopReason": "end_turn", "turnId": "push-raka-turn" });
    fan_out(&sinks, Some(chat), EVENT_PROMPT_COMPLETE, &finished);
    let asks = json!({ "requestId": "push-raka-asks" });
    fan_out(&sinks, Some(chat), EVENT_PERMISSION_REQUEST, &asks);

    let events = listener.events.lock();
    let of_chat = events.iter().filter(|event| event.chat.as_deref() == Some(chat));
    let of_chat: Vec<_> = of_chat
        .map(|event| (event.kind, event.chat_title.as_deref()))
        .collect();
    assert_eq!(of_chat, [(Kind::PermissionNeeded, Some("Raka in Shop team"))]);
}

#[test]
fn agent_event_sanitizes_and_truncates_oversized_chat_title_once() {
    let huge = format!("  \n\t{}  ", "A".repeat(100 * 1024));
    let event = events::agent_event(
        Some("chat-1"),
        EVENT_PROMPT_COMPLETE,
        &json!({ "stopReason": "end_turn", "turnId": "turn-huge" }),
        Some(huge),
    )
    .expect("turn finished event");
    let title = event.chat_title.expect("sanitized title");
    assert_eq!(title.chars().count(), 120);
    assert_eq!(title, format!("{}…", "A".repeat(119)));

    let short = events::agent_event(
        Some("chat-1"),
        EVENT_PERMISSION_REQUEST,
        &json!({ "requestId": "req-short" }),
        Some("  Fix\nlogin\tbug  ".to_string()),
    )
    .expect("permission event");
    assert_eq!(short.chat_title.as_deref(), Some("Fix login bug"));

    let blank = events::agent_event(
        Some("chat-1"),
        EVENT_QUESTION_REQUEST,
        &json!({ "questionId": "q-blank" }),
        Some("  \r\n\t ".to_string()),
    )
    .expect("question event");
    assert_eq!(blank.chat_title, None);
}

#[test]
fn permission_events_carry_the_tool_title_and_exact_once_option_ids() {
    let event = events::agent_event(
        Some("chat-2"),
        EVENT_PERMISSION_REQUEST,
        &json!({
            "requestId": "perm-options",
            "toolCall": {"title": "  Run\ttests  "},
            "options": [
                {"optionId": "allow-always", "kind": "allow_always"},
                {"optionId": "allow-once", "kind": "allow_once"},
                {"optionId": "reject-once", "kind": "reject_once"},
                {"optionId": "reject-always", "kind": "reject_always"}
            ]
        }),
        None,
    )
    .expect("permission event");
    let details = event.permission.expect("permission details");
    assert_eq!(details.tool_title.as_deref(), Some("Run tests"));
    assert_eq!(details.allow_once.as_deref(), Some("allow-once"));
    assert_eq!(details.reject_once.as_deref(), Some("reject-once"));

    let finished = events::agent_event(
        Some("chat-2"),
        EVENT_PROMPT_COMPLETE,
        &json!({"stopReason": "end_turn", "turnId": "turn-1"}),
        None,
    )
    .expect("finished event");
    assert_eq!(finished.permission, None);
}
