//! Tests for Rune Web Push state machine, protocol wiring, privacy-safe native notifications,
//! settings UI, and deep-link handling.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use client::ws::{AuthenticatedReply, Command, Output};
use model::notify::{Notice, Target};
use model::remote::{SavedHost, SavedHostRoute, SavedRouteSource};
use model::workspace::Tab;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{
    AuthHost, PushKeys, PushSubscription, RouteKind, WsError, WsRequestType,
};

use crate::State;
use crate::push::{
    ActiveSubscription, DeviceApproval, HIDDEN_BODY_FINISHED, HIDDEN_BODY_NEEDS_YOU, HIDDEN_TITLE,
    MSG_DENIED, MSG_INSECURE, MSG_IOS_NOT_INSTALLED, MSG_NOT_APPROVED, MSG_POLICY_OFF,
    MSG_REJECTED, MSG_REVOKED, MSG_UNSUPPORTED, PermissionState, PushEnvironment, PushStatus,
    build_deep_link, parse_deep_link, parse_push_payload,
};
use crate::push_storage::KeyValueStore;
use crate::tests::{loaded, present, read_reply, runtime_with, showing_alpha, tap};

#[derive(Default)]
pub(crate) struct MemoryStore {
    map: Mutex<BTreeMap<String, String>>,
    fail_writes: AtomicBool,
}

impl MemoryStore {
    pub(crate) fn set_fail_writes(&self, fail: bool) {
        self.fail_writes.store(fail, Ordering::Relaxed);
    }

    pub(crate) fn insert_raw(&self, key: &str, value: &str) {
        self.map.lock().unwrap().insert(key.to_owned(), value.to_owned());
    }

    pub(crate) fn get_raw(&self, key: &str) -> Option<String> {
        self.map.lock().unwrap().get(key).cloned()
    }
}

impl KeyValueStore for MemoryStore {
    fn get_item(&self, key: &str) -> Option<String> {
        self.map.lock().unwrap().get(key).cloned()
    }

    fn set_item(&self, key: &str, value: &str) -> Result<(), String> {
        if self.fail_writes.load(Ordering::Relaxed) {
            return Err("QuotaExceededError".into());
        }
        self.map.lock().unwrap().insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove_item(&self, key: &str) -> Result<(), String> {
        if self.fail_writes.load(Ordering::Relaxed) {
            return Err("QuotaExceededError".into());
        }
        self.map.lock().unwrap().remove(key);
        Ok(())
    }
}

pub(crate) fn saved_host(id: &str, url: &str) -> SavedHost {
    SavedHost {
        id: id.into(),
        display_name: format!("Host {id}"),
        custom_display_name: false,
        public_spki: format!("spki-{id}"),
        routes: vec![SavedHostRoute {
            url: url.into(),
            kind: RouteKind::Tunnel,
            source: SavedRouteSource::Advertised,
            first_seen_at: 1_000,
            last_seen_at: 2_000,
        }],
        archived: false,
        credentials: None,
        network_hints: Vec::new(),
    }
}

pub(crate) fn web_env() -> PushEnvironment {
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

pub(crate) fn sample_subscription() -> PushSubscription {
    PushSubscription {
        endpoint: "https://push.example/sub/abc".into(),
        keys: PushKeys { p256dh: "p256dh-key".into(), auth: "auth-secret".into() },
        expiration_time: None,
    }
}

pub(crate) fn web_state() -> State {
    let mut s = State::default();
    s.push.env = web_env();
    s.push.approval = DeviceApproval::Approved;
    s.push.store = Arc::new(MemoryStore::default());
    s.session.remote_host = Some(saved_host("host-1", "https://troupe.example"));
    s.first_run.remote_policy = Some("unrestricted".into());
    s
}

#[test]
fn state_machine_covers_unsupported_insecure_ios_denied_policy_approval_off_and_on() {
    let mut s = State::default();
    s.push.env.is_web = false;
    assert_eq!(s.push_status(), PushStatus::Native);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), None);

    s = web_state();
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

    s = web_state();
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

    s = web_state();
    s.push.env.service_worker = false;
    assert_eq!(s.push_status(), PushStatus::Unsupported);
    assert_eq!(
        s.push_status().disabled_reason(s.push.approval),
        Some("This browser does not support Web Push notifications.")
    );
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_UNSUPPORTED));

    s = web_state();
    s.push.env.push_manager = false;
    assert_eq!(s.push_status(), PushStatus::Unsupported);

    s = web_state();
    s.push.env.permission = PermissionState::Denied;
    assert_eq!(s.push_status(), PushStatus::Denied);
    assert_eq!(
        s.push_status().disabled_reason(s.push.approval),
        Some(
            "Notifications are blocked in this browser. Allow them in your browser site settings, then try again."
        )
    );
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_DENIED));

    s = web_state();
    s.first_run.remote_policy = Some("off".into());
    assert_eq!(s.push_status(), PushStatus::PolicyOff);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_POLICY_OFF));

    s = web_state();
    s.apply(Output::DeviceWaiting { approval_code: None });
    assert_eq!(s.push_status(), PushStatus::NotApproved);
    assert_eq!(
        s.push_status().disabled_reason(s.push.approval),
        Some("Approve this device on the host before turning on push notifications.")
    );
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_NOT_APPROVED));

    s.push.approval = DeviceApproval::Rejected;
    assert_eq!(s.push_status(), PushStatus::NotApproved);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_REJECTED));

    s.push.approval = DeviceApproval::Revoked;
    assert_eq!(s.push_status(), PushStatus::NotApproved);
    assert_eq!(s.push_status().disabled_reason(s.push.approval), Some(MSG_REVOKED));

    s = web_state();
    s.push.subscription_id = Some("sub-1".into());
    assert_eq!(s.push_status(), PushStatus::On);
}

#[test]
fn subscribe_sends_push_config_then_push_subscribe_with_hide_content_true() {
    let mut s = web_state();
    assert!(s.session.sync.sent.is_empty(), "passive setup must not send push requests");

    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Subscribing);
    assert_eq!(s.session.sync.sent.len(), 1);
    let config_call = match &s.session.sync.sent[0] {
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
    assert_eq!(s.push.pending_vapid_key, None);
    assert_eq!(s.push_status(), PushStatus::Subscribing);

    s.push_browser_subscribed(sample_subscription(), "https://troupe.example".into());
    assert_eq!(s.session.sync.sent.len(), 2);
    let sub_call = match &s.session.sync.sent[1] {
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
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(s.push.displayed_hide_content());

    // Updating hideContent while On re-subscribes with hideContent: false.
    s.push_set_hide_content(false);
    assert_eq!(s.session.sync.sent.len(), 3);
    let privacy_call = match &s.session.sync.sent[2] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(false));
            *call
        }
        other => panic!("expected push.subscribe update, got {other:?}"),
    };
    s.apply(Output::Reply { call: privacy_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert!(!s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.displayed_hide_content());

    // Unsubscribing sends push.unsubscribe with the stored subscription id.
    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Unsubscribing);
    let unsub_call = match &s.session.sync.sent[3] {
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
    assert!(s.session.sync.sent.is_empty());

    s = web_state();
    s.push_toggle();
    let config_call = match &s.session.sync.sent[0] {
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
    assert_eq!(parsed.deep_link, "/rune/?host=host-abc&chat=chat%2F42");
    assert_eq!(build_deep_link("host-abc", None), "/rune/?host=host-abc");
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
    assert_eq!(link.chat_id.as_deref(), Some("chat/42"));

    let hostless = parse_deep_link("?chat=s-7").expect("hostless link");
    assert_eq!(hostless.host_id, None);
    assert_eq!(hostless.chat_id.as_deref(), Some("s-7"));

    let host_only = parse_deep_link("?host=host-1").expect("host-only link");
    assert_eq!(host_only.host_id.as_deref(), Some("host-1"));
    assert_eq!(host_only.chat_id, None);

    assert_eq!(parse_deep_link("?host=&chat="), None);
    assert_eq!(parse_deep_link(""), None);
}

#[test]
fn authenticated_reply_sets_approval_and_resolves_matching_host_deep_link() {
    let mut s = State::default();
    s.push_deep_link_start("?host=host-1&chat=s1");
    assert!(s.session.chat_route.pending.is_none(), "waits until host id is confirmed");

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
    assert_eq!(s.session.chat_route.pending.as_deref(), Some("s1"));

    // A mismatched host does not open a colliding chat id on the wrong host.
    s = State::default();
    s.push_deep_link_start("?host=host-2&chat=s1");
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(AuthHost {
            id: "host-1".into(),
            public_spki: "spki-1".into(),
            display_name: "Studio".into(),
            generation: 1,
        }),
        ..Default::default()
    }));
    assert_eq!(s.session.chat_route.pending, None);
    assert_eq!(s.push.pending_deep_link, None);

    // Sanity check literal privacy constants exist for Step 2.
    assert_eq!(HIDDEN_TITLE, "Troupe");
    assert_eq!(HIDDEN_BODY_NEEDS_YOU, "An agent needs you");
    assert_eq!(HIDDEN_BODY_FINISHED, "An agent finished");
}

fn native_chat_state() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    assert!(s.session.workspace.ready, "alpha workspace ready");
    let session = json!({
        "id": "s1",
        "agentId": "a1",
        "status": "active",
        "title": "Secret production credentials",
        "activeTurn": true,
        "openTurnId": null,
        "projectId": "p-a"
    });
    s.session.chat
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
    s.session.chat.acp.turn_end_notices.insert("s1".into(), json!({ "seq": 1, "stopReason": "end_turn" }));
    s.session.chat.acp.sessions.get_mut("s1").expect("s1").active_turn = false;
    s.notify_tick(1.0, true);

    // 2. Permission needed
    let permission = json!({
        "requestId": "perm-1",
        "agentId": "a1",
        "sessionId": "s1",
        "options": [],
        "toolCall": null
    });
    s.session.chat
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
    s.session.chat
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
                id: None,
            },
            Notice {
                title: "Troupe".into(),
                body: "An agent needs you".into(),
                target: Some(Target::Chat("s1".into())),
                id: None,
            },
            Notice {
                title: "Troupe".into(),
                body: "An agent needs you".into(),
                target: Some(Target::Chat("s1".into())),
                id: None,
            },
        ]
    );

    // Clicking the notification opens chat s1.
    let target = s.notify.sent[0].target.as_ref().expect("chat target").encode();
    s.notification_clicked(&target);
    let opened = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .any(|tab| matches!(tab, Tab::AgentChat { session_id, .. } if session_id == "s1"));
    assert!(opened, "clicking the native notification opens its chat");
}

#[test]
fn native_notifications_show_details_when_hide_content_is_off() {
    let mut s = native_chat_state();
    s.push_set_hide_content(false);
    s.session.chat.acp.turn_end_notices.insert("s1".into(), json!({ "seq": 1, "stopReason": "end_turn" }));
    s.session.chat.acp.sessions.get_mut("s1").expect("s1").active_turn = false;
    s.notify_tick(1.0, true);

    assert_eq!(
        s.notify.sent,
        vec![Notice {
            title: "alpha".into(),
            body: "Secret production credentials — finished".into(),
            target: Some(Target::Chat("s1".into())),
            id: None,
        }]
    );
}

pub(crate) fn open_preferences(s: State) -> Box<Runtime<State>> {
    let mut rt = Box::new(runtime_with(s, (1280.0, 2000.0)));
    rt.update_if(|s, _| {
        s.open_settings(Some("preferences"));
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    rt
}

pub(crate) fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .any(|t| t.contains(words))
}

pub(crate) fn element_by_key(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn settings_notifications_ready_state_renders_and_handles_gestures() {
    let mut s = loaded();
    s.push.env = web_env();
    s.push.approval = DeviceApproval::Approved;
    s.first_run.remote_policy = Some("unrestricted".into());
    let mut rt = open_preferences(s);
    assert!(shows(&rt, "Push notifications on this device"));
    assert!(shows(&rt, "Hide message content"));
    let toggle = element_by_key(&rt, "push-notifications-switch").expect("push toggle");
    assert!(toggle.focusable, "enabled toggle is focusable");
    assert_eq!(toggle.label.as_deref(), Some("Push notifications on this device"));
    let hide = element_by_key(&rt, "push-hide-content").expect("hide content checkbox");
    assert!(hide.focusable, "enabled checkbox is focusable");
    assert_eq!(hide.label.as_deref(), Some("Hide message content"));
    assert!(rt.state.push.hide_content, "hideContent defaults to true");

    // User gesture on checkbox flips hideContent to false.
    tap(&mut rt, "push-hide-content");
    assert!(!rt.state.push.hide_content);

    // User gesture on toggle sends push.config.
    let before = rt.state.session.sync.sent.len();
    tap(&mut rt, "push-notifications-switch");
    assert_eq!(rt.state.push_status(), PushStatus::Subscribing);
    assert!(
        rt.state.session.sync.sent[before..]
            .iter()
            .any(|c| matches!(c, Command::Call { kind: WsRequestType::PushConfig, .. }))
    );
}

#[test]
fn unconfirmed_privacy_checkbox_retries_the_desired_value_not_its_inverse() {
    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.permission = PermissionState::Granted;
    s.push.approval = DeviceApproval::Approved;
    s.first_run.remote_policy = Some("unrestricted".into());
    s.session.remote_host = Some(saved_host("host-1", "https://troupe.example"));
    // Reload with the host's stored subscription but no confirmation yet. The user's desired
    // (and stored) privacy value is false, so the unconfirmed checkbox renders unchecked.
    s.push.subscription_id = Some("sub-42".into());
    s.push.confirmed_hide_content = None;
    s.push.hide_content = false;
    s.push.error = None;
    s.push.active_subscription = Some(ActiveSubscription {
        subscription: sample_subscription(),
        origin: "https://troupe.example".into(),
        application_server_key: Some("vapid-pub-1".into()),
    });
    s.session.sync.sent.clear();
    let mut rt = open_preferences(s);
    assert!(!rt.state.push.displayed_hide_content(), "unconfirmed subscription shows unchecked");
    assert!(shows(
        &rt,
        "Notification privacy is not yet confirmed by the host. Select to retry."
    ));

    // One click on the unchecked box must submit the desired false, never its inverse true.
    tap(&mut rt, "push-hide-content");
    assert!(!rt.state.push.hide_content);
    match &rt.state.session.sync.sent[0] {
        Command::Call { kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(false));
        }
        other => panic!("expected retry push.subscribe, got {other:?}"),
    }
}

#[test]
fn settings_notifications_insecure_state_renders_exact_wording() {
    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.secure_context = false;
    s.push.approval = DeviceApproval::Approved;
    s.first_run.remote_policy = Some("unrestricted".into());
    let mut rt = open_preferences(s);
    assert!(shows(
        &rt,
        "Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on."
    ));
    let before = rt.state.session.sync.sent.len();
    tap(&mut rt, "push-notifications-switch");
    assert_eq!(rt.state.session.sync.sent.len(), before);
    assert_eq!(rt.state.push_status(), PushStatus::Insecure);
}

#[test]
fn settings_notifications_ios_not_installed_renders_exact_wording() {
    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.is_ios = true;
    s.push.env.is_standalone = false;
    s.push.env.push_manager = false;
    s.push.approval = DeviceApproval::Approved;
    s.first_run.remote_policy = Some("unrestricted".into());
    let mut rt = open_preferences(s);
    assert!(shows(
        &rt,
        "On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here."
    ));
    let before = rt.state.session.sync.sent.len();
    tap(&mut rt, "push-notifications-switch");
    assert_eq!(rt.state.session.sync.sent.len(), before);
    assert_eq!(rt.state.push_status(), PushStatus::IosNotInstalled);
}

#[test]
fn settings_notifications_policy_off_disables_controls_with_reason() {
    let mut s = loaded();
    s.push.env = web_env();
    s.push.approval = DeviceApproval::Approved;
    s.first_run.remote_policy = Some("off".into());
    let mut rt = open_preferences(s);
    assert!(shows(&rt, "Turned off by your administrator"));
    let before = rt.state.session.sync.sent.len();
    tap(&mut rt, "push-notifications-switch");
    assert_eq!(rt.state.session.sync.sent.len(), before);
    tap(&mut rt, "push-hide-content");
    assert!(rt.state.push.hide_content, "hideContent stays locked when policy is off");
}

#[test]
fn settings_notifications_not_approved_disables_controls_with_reason() {
    let mut s = loaded();
    s.push.env = web_env();
    s.push.approval = DeviceApproval::Pending;
    s.first_run.remote_policy = Some("unrestricted".into());
    let mut rt = open_preferences(s);
    assert!(shows(&rt, MSG_NOT_APPROVED));
    let before = rt.state.session.sync.sent.len();
    tap(&mut rt, "push-notifications-switch");
    assert_eq!(rt.state.session.sync.sent.len(), before);
}

#[test]
fn settings_notifications_on_native_hides_push_manager_and_keeps_hide_content() {
    let mut s = loaded();
    s.push.env.is_web = false;
    let mut rt = open_preferences(s);
    assert!(
        !present(&rt, "push-notifications-switch"),
        "native desktop must not pretend PushManager exists"
    );
    assert!(shows(&rt, "Hide message content"));
    let hide = element_by_key(&rt, "push-hide-content").expect("hide content checkbox");
    assert!(hide.focusable);
    assert!(rt.state.push.hide_content);
    tap(&mut rt, "push-hide-content");
    assert!(!rt.state.push.hide_content);
}

#[test]
fn launch_deep_link_opens_the_target_chat_in_workspace() {
    let mut s = native_chat_state();
    s.session.chats.is_loaded = true;
    s.push_deep_link_start("?host=host-1&chat=s1");
    assert!(s.session.chat_route.pending.is_none(), "waits for host identity");

    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(AuthHost {
            id: "host-1".into(),
            public_spki: "spki-1".into(),
            display_name: "Studio".into(),
            generation: 1,
        }),
        ..Default::default()
    }));
    assert_eq!(s.session.chat_route.pending.as_deref(), Some("s1"));
    assert!(s.session.chat.opens.is_waiting_for("s1"), "a press on a notification is timed");
    assert!(s.chat_route_tick(), "tick opens the deep-linked chat");
    let opened = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .any(|tab| matches!(tab, Tab::AgentChat { session_id, .. } if session_id == "s1"));
    assert!(opened, "deep link opened chat s1 in workspace");
}

fn subscribed_web_state() -> State {
    let mut s = web_state();
    s.push.env.permission = PermissionState::Granted;
    s.push_toggle();
    let config_call = match &s.session.sync.sent[0] {
        Command::Call { call, .. } => *call,
        other => panic!("expected push.config call, got {other:?}"),
    };
    s.apply(Output::Reply {
        call: config_call,
        result: Ok(Some(json!({ "publicKey": "vapid-pub-1", "supported": true }))),
    });
    s.push_browser_subscribed(sample_subscription(), "https://troupe.example".into());
    let sub_call = match &s.session.sync.sent[1] {
        Command::Call { call, .. } => *call,
        other => panic!("expected push.subscribe call, got {other:?}"),
    };
    s.apply(Output::Reply { call: sub_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));
    s.session.sync.sent.clear();
    s
}

#[test]
fn existing_lookup_error_preserves_subscription_id_while_confirmed_absence_clears_it() {
    let mut s = web_state();
    s.push.env.permission = PermissionState::Granted;
    s.push.subscription_id = Some("sub-42".into());
    assert_eq!(s.push_status(), PushStatus::On);

    // A lookup error must not delete the saved subscription id.
    s.push_existing_discovered(Err("IndexedDB offline".into()));
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));
    assert!(s.push.existing_lookup_failed);
    assert_eq!(s.push.existing_lookup_retries, 1);

    // Repeated errors keep the subscription id and stay bounded at 1 automatic retry.
    s.push_existing_discovered(Err("IndexedDB still offline".into()));
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));
    assert_eq!(s.push.existing_lookup_retries, 1);

    // Confirmed absence clears the saved subscription id and shows Off.
    s.push_existing_discovered(Ok(None));
    assert_eq!(s.push_status(), PushStatus::Off);
    assert_eq!(s.push.subscription_id, None);
    assert!(!s.push.existing_lookup_failed);
    assert_eq!(s.push.existing_lookup_retries, 0);
}

#[test]
fn stale_privacy_update_and_unsubscribe_are_serialized_and_generation_gated() {
    let mut s = subscribed_web_state();

    // Start a privacy update, then request unsubscribe before the update replies.
    s.push_set_hide_content(false);
    assert_eq!(s.session.sync.sent.len(), 1);
    let privacy_call = match &s.session.sync.sent[0] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(false));
            *call
        }
        other => panic!("expected push.subscribe, got {other:?}"),
    };

    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Unsubscribing);
    assert!(s.push.unsubscribe_pending);
    assert_eq!(s.session.sync.sent.len(), 1, "unsubscribe waits for the in-flight privacy update");

    // When the earlier privacy update replies with a new host record id, Rune stays
    // Unsubscribing and removes that id rather than restoring On.
    s.apply(Output::Reply { call: privacy_call, result: Ok(Some(json!({ "id": "sub-99" }))) });
    assert_eq!(s.push_status(), PushStatus::Unsubscribing);
    assert!(!s.push.unsubscribe_pending);
    assert_eq!(s.session.sync.sent.len(), 2);
    let unsub_call = match &s.session.sync.sent[1] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushUnsubscribe);
            assert_eq!(*payload, json!({ "id": "sub-99" }));
            *call
        }
        other => panic!("expected push.unsubscribe, got {other:?}"),
    };

    s.apply(Output::Reply { call: unsub_call, result: Ok(Some(json!({}))) });
    assert_eq!(s.push_status(), PushStatus::Off);
    assert_eq!(s.push.subscription_id, None);

    // A late stale push.subscribe reply from an older generation cannot restore On.
    s.push_subscribe_replied(1, Ok(Some(json!({ "id": "sub-stale" }))));
    assert_eq!(s.push_status(), PushStatus::Off);
    assert_eq!(s.push.subscription_id, None);
}

#[test]
fn rejected_privacy_update_reverts_hide_content_to_last_confirmed_value() {
    let mut s = web_state();
    s.push.env.permission = PermissionState::Granted;
    s.push_set_hide_content(false);
    assert!(!s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, None);

    // Subscribe with hideContent: false confirmed by the host.
    s.push_toggle();
    let config_call = match &s.session.sync.sent[0] {
        Command::Call { call, .. } => *call,
        other => panic!("expected push.config, got {other:?}"),
    };
    s.apply(Output::Reply {
        call: config_call,
        result: Ok(Some(json!({ "publicKey": "vapid-pub-1", "supported": true }))),
    });
    s.push_browser_subscribed(sample_subscription(), "https://troupe.example".into());
    let sub_call = match &s.session.sync.sent[1] {
        Command::Call { call, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    s.apply(Output::Reply { call: sub_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    s.session.sync.sent.clear();

    // User turns hideContent on, but the host rate-limits the update.
    s.push_set_hide_content(true);
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.displayed_hide_content(), "UI shows only confirmed false while pending");
    let update_call = match &s.session.sync.sent[0] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(true));
            *call
        }
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    s.apply(Output::Reply {
        call: update_call,
        result: Err(WsError {
            code: "RATE_LIMITED".into(),
            message: "Too many push updates".into(),
            details: None,
        }),
    });

    // UI and confirmed state revert to false so Rune never implies protection is active.
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));
    assert!(!s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.displayed_hide_content());
    assert_eq!(s.push.error.as_deref(), Some("Too many push updates"));

    // Retrying succeeds and confirms hideContent: true.
    s.push_set_hide_content(true);
    let retry_call = match &s.session.sync.sent[1] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(true));
            *call
        }
        other => panic!("expected retry push.subscribe, got {other:?}"),
    };
    s.apply(Output::Reply { call: retry_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(s.push.displayed_hide_content());
    assert_eq!(s.push.error, None);
}

#[test]
fn privacy_change_before_existing_discovery_reconciles_once_subscription_is_found() {
    let mut s = web_state();
    s.push.env.permission = PermissionState::Granted;
    s.push_set_hide_content(false);
    s.push.subscription_id = Some("sub-42".into());
    s.push.confirmed_hide_content = Some(false);
    assert_eq!(s.push_status(), PushStatus::On);
    assert!(s.push.active_subscription.is_none());

    // User enables hideContent before async getSubscription() resolves.
    s.push_set_hide_content(true);
    assert!(s.session.sync.sent.is_empty(), "waits for browser subscription discovery");
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.displayed_hide_content());
    assert!(s.push.hide_content_sync_needed);

    // Once discovery finishes, Rune immediately sends the deferred privacy update.
    s.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: sample_subscription(),
        origin: "https://troupe.example".into(),
        application_server_key: None,
    })));
    assert_eq!(s.session.sync.sent.len(), 1);
    let reconcile_call = match &s.session.sync.sent[0] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(true));
            assert_eq!(payload["origin"], json!("https://troupe.example"));
            *call
        }
        other => panic!("expected reconciled push.subscribe, got {other:?}"),
    };

    s.apply(Output::Reply { call: reconcile_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(s.push.displayed_hide_content());
    assert!(!s.push.hide_content_sync_needed);
}

#[test]
fn rapid_privacy_toggles_serialize_push_subscribe_writes_in_order() {
    let mut s = subscribed_web_state();

    // Uncheck then immediately re-check before the first write settles.
    s.push_set_hide_content(false);
    s.push_set_hide_content(true);
    assert_eq!(s.session.sync.sent.len(), 1, "at most one push.subscribe is in flight");
    let first_call = match &s.session.sync.sent[0] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(false));
            *call
        }
        other => panic!("expected first push.subscribe, got {other:?}"),
    };
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(true));

    // After the first write replies, Rune immediately dispatches the newer choice (true).
    s.apply(Output::Reply { call: first_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert_eq!(s.session.sync.sent.len(), 2);
    let second_call = match &s.session.sync.sent[1] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(true));
            *call
        }
        other => panic!("expected second push.subscribe, got {other:?}"),
    };

    s.apply(Output::Reply { call: second_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(s.push.subscribe_in_flight.is_none());
    assert_eq!(s.session.sync.sent.len(), 2);
}

#[test]
fn privacy_change_reverts_and_reports_error_when_existing_discovery_exhausts_retries_and_allows_retry()
{
    let mut s = web_state();
    s.push.env.permission = PermissionState::Granted;
    s.push_set_hide_content(false);
    s.push.subscription_id = Some("sub-42".into());
    s.push.confirmed_hide_content = Some(false);
    assert_eq!(s.push_status(), PushStatus::On);
    assert!(s.push.active_subscription.is_none());

    // User turns hideContent on before discovery resolves.
    s.push_set_hide_content(true);
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(s.push.hide_content_sync_needed);

    // First lookup failure schedules an automatic retry without reverting yet.
    s.push_existing_discovered(Err("IndexedDB offline".into()));
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));
    assert_eq!(s.push.existing_lookup_retries, 1);
    assert!(s.push.hide_content);
    assert!(s.push.hide_content_sync_needed);
    assert_eq!(s.push.error, None);

    // Second lookup failure exhausts retries: revert checkbox, report error, keep subscription id.
    s.push_existing_discovered(Err("IndexedDB still offline".into()));
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));
    assert!(!s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.hide_content_sync_needed);
    assert!(s.push.existing_lookup_failed);
    assert_eq!(
        s.push.error.as_deref(),
        Some("Could not update notification privacy on the host: IndexedDB still offline")
    );

    // User retries by toggling the checkbox again; discovery recovers and syncs hideContent=true.
    s.push_set_hide_content(true);
    assert!(s.push.hide_content);
    assert!(s.push.hide_content_sync_needed);
    assert!(!s.push.existing_lookup_failed);
    assert_eq!(s.push.existing_lookup_retries, 0);
    assert_eq!(s.push.error, None);

    s.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: sample_subscription(),
        origin: "https://troupe.example".into(),
        application_server_key: None,
    })));
    assert_eq!(s.session.sync.sent.len(), 1);
    let retry_call = match &s.session.sync.sent[0] {
        Command::Call { call, kind, payload, .. } => {
            assert_eq!(*kind, WsRequestType::PushSubscribe);
            assert_eq!(payload["hideContent"], json!(true));
            *call
        }
        other => panic!("expected retried push.subscribe, got {other:?}"),
    };
    s.apply(Output::Reply { call: retry_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(!s.push.hide_content_sync_needed);
    assert_eq!(s.push.error, None);
}

#[test]
fn privacy_change_reverts_when_permission_not_granted_and_no_active_subscription() {
    let mut s = web_state();
    s.push.env.permission = PermissionState::Default;
    s.push_set_hide_content(false);
    s.push.subscription_id = Some("sub-42".into());
    s.push.confirmed_hide_content = Some(false);
    assert_eq!(s.push_status(), PushStatus::On);

    s.push_set_hide_content(true);
    assert!(!s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.hide_content_sync_needed);
    assert_eq!(
        s.push.error.as_deref(),
        Some(
            "Could not update notification privacy on the host because notification permission is not granted."
        )
    );
}

#[test]
fn privacy_change_reverts_when_permission_denied_with_stored_subscription() {
    let mut s = web_state();
    s.push_set_hide_content(false);
    s.push.subscription_id = Some("sub-42".into());
    s.push.confirmed_hide_content = Some(false);
    s.push.env.permission = PermissionState::Denied;
    assert_eq!(s.push_status(), PushStatus::Denied);

    // Must not confirm hideContent=true locally while a stored host subscription exists.
    s.push_set_hide_content(true);
    assert!(!s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.hide_content_sync_needed);
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-42"));
    assert_eq!(
        s.push.error.as_deref(),
        Some(
            "Could not update notification privacy on the host while push notifications are unavailable."
        )
    );

    // Without a stored subscription, Denied still allows updating the local default.
    s.push.subscription_id = None;
    s.push.confirmed_hide_content = None;
    s.push.error = None;
    s.push_set_hide_content(true);
    assert!(s.push.hide_content);
    assert!(s.push.displayed_hide_content());
    assert_eq!(s.push.error, None);
}

#[test]
fn failed_unsubscribe_restores_last_confirmed_hide_content() {
    let mut s = subscribed_web_state();

    // Uncheck, re-check while first write is in flight, then click disable.
    s.push_set_hide_content(false);
    s.push_set_hide_content(true);
    let first_call = match &s.session.sync.sent[0] {
        Command::Call { call, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Unsubscribing);

    // First privacy update settles with hideContent=false, then unsubscribe starts and fails.
    s.apply(Output::Reply { call: first_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    let unsub_call = match &s.session.sync.sent[1] {
        Command::Call { call, kind, .. } => {
            assert_eq!(*kind, WsRequestType::PushUnsubscribe);
            *call
        }
        other => panic!("expected push.unsubscribe, got {other:?}"),
    };
    s.apply(Output::Reply {
        call: unsub_call,
        result: Err(WsError {
            code: "PUSH_STORAGE".into(),
            message: "storage busy".into(),
            details: None,
        }),
    });

    // Returning to On must restore the host-confirmed false value rather than showing checked.
    assert_eq!(s.push_status(), PushStatus::On);
    assert!(!s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert!(!s.push.displayed_hide_content());
    assert_eq!(s.push.error.as_deref(), Some("storage busy"));
}

#[test]
fn pending_privacy_update_shows_pending_description_in_settings() {
    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.permission = PermissionState::Granted;
    s.push.approval = DeviceApproval::Approved;
    s.push.store = Arc::new(MemoryStore::default());
    s.session.remote_host = Some(saved_host("host-1", "https://troupe.example"));
    s.first_run.remote_policy = Some("unrestricted".into());
    s.push.subscription_id = Some("sub-42".into());
    s.push.active_subscription = Some(ActiveSubscription {
        subscription: sample_subscription(),
        origin: "https://troupe.example".into(),
        application_server_key: None,
    });
    s.push.hide_content = false;
    s.push.confirmed_hide_content = Some(false);
    s.push_set_hide_content(true);
    assert!(!s.push.displayed_hide_content());
    let rt = open_preferences(s);
    assert!(shows(&rt, "Updating notification privacy on the host…"));
}
