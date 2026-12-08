//! Tests for Rune Web Push state machine, protocol wiring, privacy-safe native notifications,
//! settings UI, and deep-link handling.

use client::ws::{AuthenticatedReply, Command, Output};
use model::notify::{Notice, Target};
use model::workspace::Tab;
use serde_json::{Value, json};
use troupe_protocol::ws::{AuthHost, PushKeys, PushSubscription, WsError, WsRequestType};

use crate::State;
use crate::tests::{read_reply, showing_alpha};
use crate::push::{
    DeviceApproval, HIDDEN_BODY_FINISHED, HIDDEN_BODY_NEEDS_YOU, HIDDEN_TITLE, MSG_DENIED,
    MSG_INSECURE, MSG_IOS_NOT_INSTALLED, MSG_NOT_APPROVED, MSG_POLICY_OFF, MSG_REJECTED,
    MSG_REVOKED, MSG_UNSUPPORTED, PermissionState, PushEnvironment, PushStatus, build_deep_link,
    parse_deep_link, parse_push_payload,
};

fn web_env() -> PushEnvironment {
    PushEnvironment {
        is_web: true,
        secure_context: true,
        is_ios: false,
        is_standalone: false,
        service_worker: true,
        push_manager: true,
        notification: true,
        permission: PermissionState::Default,
        origin: "https://troupe.example".into(),
    }
}

fn sample_subscription() -> PushSubscription {
    PushSubscription {
        endpoint: "https://push.example/sub/abc".into(),
        keys: PushKeys { p256dh: "p256dh-key".into(), auth: "auth-secret".into() },
        expiration_time: None,
    }
}

fn web_state() -> State {
    let mut s = State::default();
    s.push.env = web_env();
    s.push.approval = DeviceApproval::Approved;
    s.first_run.remote_policy = Some("unrestricted".into());
    s
}

#[test]
fn state_machine_covers_unsupported_insecure_ios_denied_policy_approval_off_and_on() {
    let mut s = State::default();
    s.push.env.is_web = false;
    assert_eq!(s.push_status(), PushStatus::Native);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), None);

    let mut s = web_state();
    assert_eq!(s.push_status(), PushStatus::Off);
    assert!(s.push.hide_content, "hideContent defaults to true");

    s.push.env.secure_context = false;
    assert_eq!(s.push_status(), PushStatus::Insecure);
    assert_eq!(
        s.push_status().disabled_reason(s.push.approval),
        Some(
            "Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on."
        )
    );
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_INSECURE));

    let mut s = web_state();
    s.push.env.is_ios = true;
    s.push.env.is_standalone = false;
    s.push.env.push_manager = false;
    assert_eq!(s.push_status(), PushStatus::IosNotInstalled);
    assert_eq!(
        s.push_status().disabled_reason(s.push.approval),
        Some("On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.")
    );
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_IOS_NOT_INSTALLED));

    s.push.env.is_standalone = true;
    s.push.env.push_manager = true;
    assert_eq!(s.push_status(), PushStatus::Off);

    let mut s = web_state();
    s.push.env.service_worker = false;
    assert_eq!(s.push_status(), PushStatus::Unsupported);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_UNSUPPORTED));

    let mut s = web_state();
    s.push.env.push_manager = false;
    assert_eq!(s.push_status(), PushStatus::Unsupported);

    let mut s = web_state();
    s.push.env.permission = PermissionState::Denied;
    assert_eq!(s.push_status(), PushStatus::Denied);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_DENIED));

    let mut s = web_state();
    s.first_run.remote_policy = Some("off".into());
    assert_eq!(s.push_status(), PushStatus::PolicyOff);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_POLICY_OFF));

    let mut s = web_state();
    s.apply(Output::DeviceWaiting);
    assert_eq!(s.push_status(), PushStatus::NotApproved);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_NOT_APPROVED));

    s.push.approval = DeviceApproval::Rejected;
    assert_eq!(s.push_status(), PushStatus::NotApproved);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_REJECTED));

    s.push.approval = DeviceApproval::Revoked;
    assert_eq!(s.push_status(), PushStatus::NotApproved);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_REVOKED));

    let mut s = web_state();
    s.push.subscription_id = Some("sub-1".into());
    assert_eq!(s.push_status(), PushStatus::On);
}

#[test]
fn subscribe_sends_push_config_then_push_subscribe_with_hide_content_true() {
    let mut s = web_state();
    assert!(s.sync.sent.is_empty(), "passive setup must not send push requests");

    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Subscribing);
    assert_eq!(s.sync.sent.len(), 1);
    let config_call = match &s.sync.sent[0] {
        Command::Call { call, kind, payload, ledgered } => {
            assert_eq!(*kind, WsRequestType::PushConfig);
            assert_eq!(*payload, json!({}));
            assert!(!ledgered);
            *call
        }
        other => panic!("expected push.config call, got {other:?}"),
    };

    s.apply(Output::Reply {
        call: config_call,
        result: Ok(Some(json!({ "publicKey": "vapid-pub-1", "supported": true }))),
    });
    assert_eq!(s.push.pending_vapid_key.as_deref(), Some("vapid-pub-1"));

    s.push_browser_subscribed(sample_subscription(), "https://troupe.example".into());
    assert_eq!(s.sync.sent.len(), 2);
    let sub_call = match &s.sync.sent[1] {
        Command::Call { call, kind, payload, ledgered } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert!(*ledgered);
            assert_eq!(payload["origin"], json!("https://troupe.example"));
            assert_eq!(payload["hideContent"], json!(true));
            assert_eq!(payload["subscription"]["endpoint"], json!("https://push.example/sub/abc"));
            assert_eq!(payload["subscription"]["keys"]["p256dh"], json!("p256dh-key"));
            assert_eq!(payload["subscription"]["keys"]["auth"], json!("auth-secret"));
            *call
        }
        other => panic!("expected push.subscribe call, got {other:?}"),
    };

    s.apply(Output::Reply { call: sub_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));

    // Updating hideContent while On re-subscribes with hideContent: false.
    s.push_set_hide_content(false);
    assert_eq!(s.sync.sent.len(), 3);
    match &s.sync.sent[2] {
        Command::Call { kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(false));
        }
        other => panic!("expected push.subscribe update, got {other:?}"),
    }

    // Unsubscribing sends push.unsubscribe with the stored subscription id.
    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Unsubscribing);
    let unsub_call = match &s.sync.sent[3] {
        Command::Call { call, kind, payload, ledgered } => {
            assert_eq!(*kind, WsRequestType::PushUnsubscribe);
            assert!(*ledgered);
            assert_eq!(*payload, json!({ "id": "sub-42" }));
            *call
        }
        other => panic!("expected push.unsubscribe call, got {other:?}"),
    };

    s.apply(Output::Reply { call: unsub_call, result: Ok(Some(json!({}))) });
    assert_eq!(s.push_status(), PushStatus::Off);
    assert_eq!(s.push.subscription_id, None);
}

#[test]
fn toggle_in_disabled_state_does_nothing_and_pending_error_disables_push() {
    let mut s = web_state();
    s.push.env.secure_context = false;
    s.push_toggle();
    assert!(s.sync.sent.is_empty());

    let mut s = web_state();
    s.push_toggle();
    let config_call = match &s.sync.sent[0] {
        Command::Call { call, .. } => *call,
        other => panic!("expected call, got {other:?}"),
    };
    s.apply(Output::Reply {
        call: config_call,
        result: Err(WsError {
            code: "DEVICE_PENDING".into(),
            message: "push request refused".into(),
            details: None,
        }),
    });
    assert_eq!(s.push_status(), PushStatus::NotApproved);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_NOT_APPROVED));
}

#[test]
fn push_payload_validates_version_builds_deep_link_and_ignores_payload_url() {
    let raw = json!({
        "v": 1,
        "eventId": "evt-99",
        "hostId": "host-abc",
        "chatId": "chat/42",
        "kind": "permission_needed",
        "url": "https://evil.example/phish?steal=1",
        "title": "Troupe",
        "body": "An agent needs you"
    })
    .to_string();

    let parsed = parse_push_payload(&raw).expect("valid v1 payload");
    assert_eq!(parsed.tag, "evt-99");
    assert_eq!(parsed.host_id, "host-abc");
    assert_eq!(parsed.chat_id.as_deref(), Some("chat/42"));
    assert_eq!(parsed.deep_link, "/?host=host-abc&chat=chat%2F42");
    assert_eq!(build_deep_link("host-abc", None), "/?host=host-abc");
    assert_ne!(parsed.deep_link, "https://evil.example/phish?steal=1");

    // Non-v1 payload is rejected.
    let v2 = json!({
        "v": 2,
        "eventId": "evt-99",
        "hostId": "host-abc",
        "kind": "turn_finished",
        "url": "/",
        "title": "Troupe",
        "body": "An agent finished"
    })
    .to_string();
    assert_eq!(parse_push_payload(&v2), None);
}

#[test]
fn deep_link_parse_handles_host_and_chat_and_ignores_invalid() {
    let link = parse_deep_link("?host=host-1&chat=chat%2F42").expect("valid link");
    assert_eq!(link.host_id.as_deref(), Some("host-1"));
    assert_eq!(link.chat_id, "chat/42");

    let hostless = parse_deep_link("?chat=s-7").expect("hostless link");
    assert_eq!(hostless.host_id, None);
    assert_eq!(hostless.chat_id, "s-7");

    assert_eq!(parse_deep_link("?host=host-1"), None);
    assert_eq!(parse_deep_link(""), None);
}

#[test]
fn authenticated_reply_sets_approval_and_resolves_matching_host_deep_link() {
    let mut s = State::default();
    s.push_deep_link_start("?host=host-1&chat=s1");
    assert!(s.chat_route.pending.is_none(), "waits until host id is confirmed");

    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(AuthHost {
            id: "host-1".into(),
            public_spki: "spki-1".into(),
            display_name: "Studio".into(),
            generation: 1,
        }),
        ..Default::default()
    }));
    assert_eq!(s.push.approval, DeviceApproval::Approved);
    assert_eq!(s.chat_route.pending.as_deref(), Some("s1"));

    // A mismatched host does not open a colliding chat id on the wrong host.
    let mut other = State::default();
    other.push_deep_link_start("?host=host-2&chat=s1");
    other.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(AuthHost {
            id: "host-1".into(),
            public_spki: "spki-1".into(),
            display_name: "Studio".into(),
            generation: 1,
        }),
        ..Default::default()
    }));
    assert_eq!(other.chat_route.pending, None);
    assert_eq!(other.push.pending_deep_link, None);

    // Sanity check literal privacy constants exist for Step 2.
    assert_eq!(HIDDEN_TITLE, "Troupe");
    assert_eq!(HIDDEN_BODY_NEEDS_YOU, "An agent needs you");
    assert_eq!(HIDDEN_BODY_FINISHED, "An agent finished");
}

fn native_chat_state() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(7, Value::Null));
    s.apply(read_reply(8, Value::Null));
    assert!(s.workspace.ready, "alpha workspace ready");
    let session = json!({
        "id": "s1",
        "agentId": "a1",
        "status": "active",
        "title": "Secret production credentials",
        "activeTurn": true,
        "openTurnId": null,
        "projectId": "p-a"
    });
    s.chat
        .acp
        .sessions
        .insert("s1".into(), serde_json::from_value(session).expect("a session"));
    s.notify_tick(0.0, true);
    s
}

#[test]
fn native_notifications_hide_content_by_default_and_click_opens_chat() {
    let mut s = native_chat_state();
    assert_eq!(s.push_status(), PushStatus::Native);
    assert!(s.push.hide_content, "hideContent defaults to true on native");

    // 1. Turn finished
    s.chat.acp.turn_end_notices.insert("s1".into(), json!({ "seq": 1, "stopReason": "end_turn" }));
    s.chat.acp.sessions.get_mut("s1").expect("s1").active_turn = false;
    s.notify_tick(1.0, true);

    // 2. Permission needed
    let permission = json!({
        "requestId": "perm-1",
        "agentId": "a1",
        "sessionId": "s1",
        "options": [],
        "toolCall": null
    });
    s.chat
        .acp
        .pending_permissions
        .insert("perm-1".into(), serde_json::from_value(permission).expect("permission"));
    s.notify_tick(2.0, true);

    // 3. Question waiting
    let question = json!({
        "questionId": "q-1",
        "agentId": "a1",
        "sessionId": "s1",
        "question": "Continue deployment?",
        "options": []
    });
    s.chat
        .acp
        .pending_questions
        .insert("q-1".into(), serde_json::from_value(question).expect("question"));
    s.notify_tick(3.0, true);

    assert_eq!(
        s.notify.sent,
        vec![
            Notice {
                title: "Troupe".into(),
                body: "An agent finished".into(),
                target: Some(Target::Chat("s1".into())),
            },
            Notice {
                title: "Troupe".into(),
                body: "An agent needs you".into(),
                target: Some(Target::Chat("s1".into())),
            },
            Notice {
                title: "Troupe".into(),
                body: "An agent needs you".into(),
                target: Some(Target::Chat("s1".into())),
            },
        ]
    );

    // Clicking the notification opens chat s1.
    let target = s.notify.sent[0].target.as_ref().expect("chat target").encode();
    s.notification_clicked(&target);
    let opened = model::workspace::leaves(s.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .any(|tab| matches!(tab, Tab::AgentChat { session_id, .. } if session_id == "s1"));
    assert!(opened, "clicking the native notification opens its chat");
}

#[test]
fn native_notifications_show_details_when_hide_content_is_off() {
    let mut s = native_chat_state();
    s.push_set_hide_content(false);
    s.chat.acp.turn_end_notices.insert("s1".into(), json!({ "seq": 1, "stopReason": "end_turn" }));
    s.chat.acp.sessions.get_mut("s1").expect("s1").active_turn = false;
    s.notify_tick(1.0, true);

    assert_eq!(
        s.notify.sent,
        vec![Notice {
            title: "alpha".into(),
            body: "Secret production credentials — finished".into(),
            target: Some(Target::Chat("s1".into())),
        }]
    );
}
