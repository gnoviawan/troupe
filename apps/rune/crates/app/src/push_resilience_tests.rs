//! Regression tests for Devin review findings 1, 2, 3, 4, and 6:
//! 1. Host-scoped push subscription storage & shared browser subscription preservation.
//! 2. Rune `/rune/?host=...&chat=...` deep links and in-place `troupe:push-navigate` delivery.
//! 3. Bounded 3-second offline cached-chat fallback and saved-host route navigation.
//! 4. Strictly host-confirmed `hideContent` display, storage failure surfacing, and ambiguous failure handling.
//! 6. Browser subscribe kickoff failure recovery.

use std::sync::Arc;

use client::link::Status;
use client::ws::{AuthenticatedReply, Command, Output};
use model::remote::{RouteNetworkHint, SavedHost, SavedHostRoute, SavedRouteSource};
use serde_json::json;
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource, WsError, WsRequestType};

use crate::State;
use crate::new_chat::QuickView;
use crate::offline_chat_cache::{ChatCacheStore, NativeChatCacheStore};
use crate::push::{
    ActiveSubscription, DEEP_LINK_FALLBACK_TIMEOUT_SECS, DeepLink, DeepLinkOutcome, DeviceApproval,
    PUSH_MOVE_CONFIRM, PermissionState, PushBusy, PushHostRef, PushStatus, build_deep_link,
    build_saved_host_deep_link_url, pick_saved_host_route_url,
};
use crate::push_platform::{bridge, parse_unsubscribe_wire};
use crate::push_storage::{
    KeyValueStore, LAST_HOST_ID_STORAGE_KEY, NativeFileStore, PUSH_SUBSCRIPTIONS_STORAGE_KEY,
    PUSH_SUBSCRIPTION_STORAGE_KEY, StoredPushSubscription, has_other_endpoint_owner,
    hide_content_storage_key, load_hide_content_for_host, read_subscription_for_host,
    write_subscription,
};
use crate::push_tests::{
    MemoryStore, open_preferences, sample_subscription, saved_host, shows, web_env, web_state,
};
use crate::tests::{loaded, tap};

fn auth_host(id: &str, name: &str) -> AuthHost {
    AuthHost {
        id: id.into(),
        public_spki: format!("spki-{id}"),
        display_name: name.into(),
        generation: 1,
    }
}

fn insert_cached_session(s: &mut State, chat_id: &str) {
    let session = json!({
        "id": chat_id,
        "agentId": "a1",
        "status": "active",
        "title": "Cached chat",
        "activeTurn": false,
        "openTurnId": null,
        "projectId": "p-a"
    });
    s.session.chat
        .acp
        .sessions
        .insert(chat_id.into(), serde_json::from_value(session).expect("valid cached session"));
    s.session.chat.loaded.insert(chat_id.into());
}

fn subscribe_current_host(s: &mut State, sub_id: &str, endpoint: &str) {
    s.push.env.permission = PermissionState::Granted;
    let before = s.session.sync.sent.len();
    s.push_toggle();
    let config_call = match &s.session.sync.sent[before] {
        Command::Call { call, kind: WsRequestType::PushConfig, .. } => *call,
        other => panic!("expected push.config, got {other:?}"),
    };
    s.apply(Output::Reply {
        call: config_call,
        result: Ok(Some(json!({ "publicKey": "vapid-pub-1", "supported": true }))),
    });
    let mut sub = sample_subscription();
    sub.endpoint = endpoint.into();
    s.push_browser_subscribed(sub, "https://troupe.example".into());
    let sub_call = match &s.session.sync.sent[before + 1] {
        Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    s.apply(Output::Reply { call: sub_call, result: Ok(Some(json!({ "id": sub_id }))) });
    assert_eq!(s.push_status(), PushStatus::On);
    assert_eq!(s.push.subscription_id.as_deref(), Some(sub_id));
}

// ---------------------------------------------------------------------------
// Finding 1: Host-keyed push storage & shared browser subscription protection
// ---------------------------------------------------------------------------

#[test]
fn host_keyed_storage_isolates_two_hosts_and_preserves_shared_browser_subscription() {
    bridge::reset_test_counters();
    let shared_store = Arc::new(MemoryStore::default());
    let shared_endpoint = "https://push.example/shared-endpoint";

    // Host A subscribes with hideContent: false.
    let mut host_a = web_state();
    host_a.push.store = shared_store.clone();
    host_a.session.remote_host = Some(saved_host("host-a", "https://troupe.example"));
    host_a.push_set_hide_content(false);
    subscribe_current_host(&mut host_a, "sub-a", shared_endpoint);

    // Host B authenticates against the same localStorage without inheriting Host A's state.
    let mut host_b = web_state();
    host_b.push.store = shared_store.clone();
    host_b.session.remote_host = None;
    host_b.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-b", "Beta")),
        ..Default::default()
    }));
    assert_eq!(host_b.push_status(), PushStatus::Off);
    assert_eq!(host_b.push.subscription_id, None);
    assert!(host_b.push.hide_content, "host-b keeps default hideContent: true");
    assert_eq!(
        hide_content_storage_key(Some("host-a")),
        "troupe-host:host-a:troupe.push.hideContent"
    );
    assert_eq!(
        hide_content_storage_key(Some("host-b")),
        "troupe-host:host-b:troupe.push.hideContent"
    );
    assert_eq!(hide_content_storage_key(Some("local")), "troupe.push.hideContent");

    // Host B subscribes with the same browser endpoint and hideContent: true.
    subscribe_current_host(&mut host_b, "sub-b", shared_endpoint);
    assert_eq!(
        read_subscription_for_host(shared_store.as_ref(), "host-a").map(|r| r.id),
        Some("sub-a".into())
    );
    assert_eq!(
        read_subscription_for_host(shared_store.as_ref(), "host-b").map(|r| r.id),
        Some("sub-b".into())
    );
    assert!(has_other_endpoint_owner(shared_store.as_ref(), "host-b", shared_endpoint));

    // Unsubscribing Host B removes ONLY Host B's record and does NOT call browser unsubscribe.
    let before = host_b.session.sync.sent.len();
    host_b.push_toggle();
    let unsub_b = match &host_b.session.sync.sent[before] {
        Command::Call { call, kind: WsRequestType::PushUnsubscribe, payload, .. } => {
            assert_eq!(*payload, json!({ "id": "sub-b" }));
            *call
        }
        other => panic!("expected push.unsubscribe for host-b, got {other:?}"),
    };
    host_b.apply(Output::Reply { call: unsub_b, result: Ok(Some(json!({}))) });
    assert_eq!(host_b.push_status(), PushStatus::Off);
    assert_eq!(bridge::browser_unsubscribe_calls(), 0);
    assert_eq!(read_subscription_for_host(shared_store.as_ref(), "host-b"), None);
    assert_eq!(
        read_subscription_for_host(shared_store.as_ref(), "host-a").map(|r| r.id),
        Some("sub-a".into())
    );

    // Unsubscribing Host A (now the last owner of the endpoint) DOES call browser unsubscribe once.
    let before_a = host_a.session.sync.sent.len();
    host_a.push_toggle();
    let unsub_a = match &host_a.session.sync.sent[before_a] {
        Command::Call { call, kind: WsRequestType::PushUnsubscribe, payload, .. } => {
            assert_eq!(*payload, json!({ "id": "sub-a" }));
            *call
        }
        other => panic!("expected push.unsubscribe for host-a, got {other:?}"),
    };
    host_a.apply(Output::Reply { call: unsub_a, result: Ok(Some(json!({}))) });
    assert_eq!(host_a.push_status(), PushStatus::Off);
    assert_eq!(bridge::browser_unsubscribe_calls(), 1);
    assert_eq!(shared_store.get_raw(PUSH_SUBSCRIPTIONS_STORAGE_KEY), None);
}

#[test]
fn unattributed_legacy_record_protects_shared_endpoint_and_mismatch_is_not_active() {
    bridge::reset_test_counters();
    let store = Arc::new(MemoryStore::default());
    // Unattributed legacy record (no hostId) sharing the endpoint protects browser unsubscribe.
    store.insert_raw(
        PUSH_SUBSCRIPTION_STORAGE_KEY,
        r#"{"id":"legacy-sub","endpoint":"https://push.example/legacy","hideContent":true}"#,
    );
    assert!(has_other_endpoint_owner(
        store.as_ref(),
        "host-a",
        "https://push.example/legacy"
    ));

    // Endpoint mismatch during browser discovery does not treat host-a's record as active.
    let mut s = web_state();
    s.push.store = store.clone();
    s.session.remote_host = Some(saved_host("host-a", "https://troupe.example"));
    write_subscription(
        store.as_ref(),
        &StoredPushSubscription {
            host_id: "host-a".into(),
            id: "sub-a".into(),
            endpoint: "https://push.example/host-a".into(),
            hide_content: true,
            public_key: None,
            host_name: None,
            superseded_by_host_id: None,
            superseded_by_host_name: None,
        },
    )
    .expect("write host-a record");
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-a", "Alpha")),
        ..Default::default()
    }));
    assert_eq!(s.push.subscription_id.as_deref(), Some("sub-a"));

    let mut other_sub = sample_subscription();
    other_sub.endpoint = "https://push.example/other-host".into();
    s.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: other_sub,
        origin: "https://troupe.example".into(),
        application_server_key: None,
    })));
    assert_eq!(s.push_status(), PushStatus::Off);
    assert_eq!(s.push.subscription_id, None);
    // Host-a's stored record is untouched in storage.
    assert_eq!(
        read_subscription_for_host(store.as_ref(), "host-a").map(|r| r.id),
        Some("sub-a".into())
    );
}

// ---------------------------------------------------------------------------
// Finding 2: Rune `/rune/?host=...&chat=...` URLs and in-place navigate
// ---------------------------------------------------------------------------

#[test]
fn deep_links_target_rune_mount_and_in_place_navigate_opens_matching_chat() {
    bridge::reset_test_counters();
    assert_eq!(build_deep_link("host-1", Some("chat/9")), "/rune/?host=host-1&chat=chat%2F9");
    assert_eq!(build_deep_link("host-1", None), "/rune/?host=host-1");

    let mut s = web_state();
    let outcome = s.push_deep_link_receive(
        DeepLink { host_id: Some("host-1".into()), chat_id: Some("chat-99".into()) },
        10.0,
    );
    assert_eq!(outcome, DeepLinkOutcome::OpenedChat);
    assert_eq!(s.session.chat_route.pending.as_deref(), Some("chat-99"));
    assert_eq!(bridge::clear_query_calls(), 0, "in-place navigate does not touch address bar");

    // Host-only deep link clears any older queued chat and opens host workspace.
    let home = s.push_deep_link_receive(
        DeepLink { host_id: Some("host-1".into()), chat_id: None },
        11.0,
    );
    assert_eq!(home, DeepLinkOutcome::OpenedHostHome);
    assert_eq!(s.session.chat_route.pending, None);
}

// ---------------------------------------------------------------------------
// Finding 3: Bounded 3s offline cached-chat fallback & saved-host navigation
// ---------------------------------------------------------------------------

#[test]
fn offline_deep_link_waits_3s_then_opens_cached_chat_for_matching_stored_host() {
    bridge::reset_test_counters();
    let store = Arc::new(MemoryStore::default());
    store.insert_raw(LAST_HOST_ID_STORAGE_KEY, "host-1");

    let mut s = web_state();
    s.push.store = store;
    s.session.remote_host = None;
    s.session.status = Status::Connecting;
    s.now = 10.0;
    s.session.chats.is_loaded = true;
    s.session.workspace.ready = true;
    insert_cached_session(&mut s, "s1");

    s.push_deep_link_start("?host=host-1&chat=s1");
    assert_eq!(s.session.chat_route.pending, None);
    assert_eq!(DEEP_LINK_FALLBACK_TIMEOUT_SECS, 3.0);

    // Before 3.0s elapsed: still waiting for live host auth; next wake scheduled at 13.0s.
    let (changed_early, wake_early) = s.push_tick(12.9);
    assert!(!changed_early);
    assert_eq!(wake_early, Some(13.0));
    assert_eq!(s.session.chat_route.pending, None);
    assert_eq!(bridge::clear_query_calls(), 0);

    // At 3.0s elapsed: opens cached chat while keeping pending_deep_link alive until live auth.
    let (changed_due, wake_due) = s.push_tick(13.0);
    assert!(changed_due);
    assert_eq!(wake_due, None);
    assert_eq!(s.session.chat_route.pending.as_deref(), Some("s1"));
    assert!(s.push.pending_deep_link.is_some());
    assert_eq!(bridge::clear_query_calls(), 0, "keeps query until live auth confirms host");

    // When live auth later confirms matching host-1, pending link clears and URL query is stripped.
    s.session.chat_route.pending = None;
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-1", "Studio")),
        ..Default::default()
    }));
    assert_eq!(s.push.pending_deep_link, None);
    assert_eq!(s.session.chat_route.pending, None, "does not re-open already-opened cached chat");
    assert_eq!(bridge::clear_query_calls(), 1);
}

#[test]
fn offline_deep_link_stays_pending_when_chat_list_is_not_loaded() {
    let store = Arc::new(MemoryStore::default());
    store.insert_raw(LAST_HOST_ID_STORAGE_KEY, "host-1");

    let mut s = web_state();
    s.push.store = store;
    s.session.remote_host = None;
    s.session.status = Status::HostOffline;
    s.now = 5.0;
    s.session.chats.is_loaded = false;
    s.session.workspace.ready = false;
    insert_cached_session(&mut s, "s1");

    s.push_deep_link_start("?host=host-1&chat=s1");
    assert_eq!(s.session.chat_route.pending, None);
    assert!(
        s.push.pending_deep_link.as_ref().is_some_and(|p| !p.offline_fallback_applied),
        "must not mark offline fallback applied while chat list is unloaded"
    );
}

#[test]
fn offline_deep_link_refuses_cached_fallback_when_stored_host_differs() {
    let store = Arc::new(MemoryStore::default());
    store.insert_raw(LAST_HOST_ID_STORAGE_KEY, "host-other");

    let mut s = web_state();
    s.push.store = store;
    s.session.remote_host = None;
    s.session.status = Status::HostOffline;
    s.now = 5.0;
    insert_cached_session(&mut s, "s1");

    s.push_deep_link_start("?host=host-1&chat=s1");
    assert_eq!(s.session.chat_route.pending, None);
    assert!(s.push.pending_deep_link.is_some());
}

#[test]
fn saved_host_route_selection_prefers_https_hint_direct_and_navigates_on_mismatch() {
    let host_b = SavedHost {
        id: "host-b".into(),
        display_name: "Beta".into(),
        custom_display_name: false,
        public_spki: "spki-host-b".into(),
        routes: vec![
            SavedHostRoute {
                url: "http://192.168.1.50:8080".into(),
                kind: RouteKind::Lan,
                source: SavedRouteSource::Advertised,
                first_seen_at: 100,
                last_seen_at: 500,
            },
            SavedHostRoute {
                url: "https://tunnel-b.example".into(),
                kind: RouteKind::Tunnel,
                source: SavedRouteSource::Advertised,
                first_seen_at: 100,
                last_seen_at: 400,
            },
            SavedHostRoute {
                url: "https://tailnet-b.example".into(),
                kind: RouteKind::Tailnet,
                source: SavedRouteSource::Advertised,
                first_seen_at: 100,
                last_seen_at: 300,
            },
        ],
        archived: false,
        credentials: None,
        network_hints: vec![RouteNetworkHint {
            epoch: 1,
            route_url: "https://tunnel-b.example".into(),
            last_success_at: 450,
        }],
    };
    // Prefers HTTPS + network hint over direct HTTPS tailnet and HTTP LAN.
    assert_eq!(
        pick_saved_host_route_url(&host_b, "https://host-a.example"),
        Some("https://tunnel-b.example".into())
    );
    // Excludes current origin and falls back to HTTPS direct tailnet.
    assert_eq!(
        pick_saved_host_route_url(&host_b, "https://tunnel-b.example"),
        Some("https://tailnet-b.example".into())
    );
    assert_eq!(
        build_saved_host_deep_link_url("https://tunnel-b.example/", "host-b", Some("chat/7")),
        Some("https://tunnel-b.example/rune/?host=host-b&chat=chat%2F7".into())
    );

    // On host mismatch, Rune navigates to host-b's saved route `/rune/?host=host-b&chat=s1`.
    let mut s = web_state();
    s.push.env.origin = "https://host-a.example".into();
    s.session.remote_host = Some(saved_host("host-a", "https://host-a.example"));
    let now_ms = crate::ids::now_ms() as u64;
    s.remote_hosts
        .upsert_host(
            &auth_host("host-b", "Beta"),
            &[
                Route {
                    url: "http://192.168.1.50:8080".into(),
                    kind: RouteKind::Lan,
                    source: RouteSource::Advertised,
                },
                Route {
                    url: "https://host-b.example".into(),
                    kind: RouteKind::Tunnel,
                    source: RouteSource::Advertised,
                },
            ],
            now_ms,
        )
        .expect("upsert host-b");

    let outcome = s.push_deep_link_receive(
        DeepLink { host_id: Some("host-b".into()), chat_id: Some("s1".into()) },
        20.0,
    );
    assert_eq!(outcome, DeepLinkOutcome::SwitchedHost);
    assert_eq!(
        s.push.last_navigation.as_deref(),
        Some("https://host-b.example/rune/?host=host-b&chat=s1")
    );
    assert_eq!(s.session.chat_route.pending, None);
}

// ---------------------------------------------------------------------------
// Finding 4: Host-confirmed hideContent UI, storage error, ambiguous failure
// ---------------------------------------------------------------------------

#[test]
fn reloaded_web_subscription_shows_unconfirmed_false_until_host_confirms() {
    let store = Arc::new(MemoryStore::default());
    write_subscription(
        store.as_ref(),
        &StoredPushSubscription {
            host_id: "host-1".into(),
            id: "sub-42".into(),
            endpoint: "https://push.example/sub/abc".into(),
            hide_content: true,
            public_key: None,
            host_name: None,
            superseded_by_host_id: None,
            superseded_by_host_name: None,
        },
    )
    .expect("persist record");

    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.permission = PermissionState::Granted;
    s.push.store = store;
    s.first_run.remote_policy = Some("unrestricted".into());

    // Authenticate as host-1: desired hideContent is true, but host confirmation is None,
    // and Rune does NOT auto-replay unverified localStorage over the host on reload.
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-1", "Studio")),
        ..Default::default()
    }));
    assert_eq!(s.push_status(), PushStatus::On);
    assert!(s.push.hide_content);
    assert_eq!(s.push.confirmed_hide_content, None);
    assert!(!s.push.displayed_hide_content(), "must NOT show checked before host confirms");

    let sent_before = s.session.sync.sent.len();
    s.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: sample_subscription(),
        origin: "https://troupe.example".into(),
        application_server_key: None,
    })));
    assert_eq!(s.session.sync.sent.len(), sent_before, "reload never auto-writes stale storage to host");

    // Settings UI displays unconfirmed retry copy until the user explicitly confirms.
    let rt = open_preferences(s);
    assert!(!rt.state.push.displayed_hide_content());
    assert!(shows(&rt, "Notification privacy is not yet confirmed by the host. Select to retry."));
}

#[test]
fn ambiguous_host_write_failure_clears_confirmation_and_renders_retry_state() {
    let store = Arc::new(MemoryStore::default());
    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.permission = PermissionState::Granted;
    s.push.approval = DeviceApproval::Approved;
    s.push.store = store;
    s.session.remote_host = Some(saved_host("host-1", "https://troupe.example"));
    s.first_run.remote_policy = Some("unrestricted".into());
    subscribe_current_host(&mut s, "sub-42", "https://push.example/sub/abc");
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(s.push.displayed_hide_content());

    // User unchecks hideContent; host fails with ambiguous PUSH_STORAGE (write outcome unknown).
    let before = s.session.sync.sent.len();
    s.push_set_hide_content(false);
    let call = match &s.session.sync.sent[before] {
        Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    s.apply(Output::Reply {
        call,
        result: Err(WsError {
            code: "PUSH_STORAGE".into(),
            message: "disk I/O timeout".into(),
            details: None,
        }),
    });

    // Must NOT revert to claiming confirmed true; UI shows unconfirmed false + retry copy + error.
    assert_eq!(s.push.confirmed_hide_content, None);
    assert!(!s.push.displayed_hide_content());
    assert_eq!(
        s.push.error.as_deref(),
        Some("Notification privacy is unconfirmed on the host: disk I/O timeout")
    );

    let mut rt = open_preferences(s);
    assert!(shows(&rt, "Notification privacy is not yet confirmed by the host. Select to retry."));
    assert!(shows(&rt, "Notification privacy is unconfirmed on the host: disk I/O timeout"));

    // Selecting the unconfirmed checkbox retries the requested value (false), not !display.
    let before_retry = rt.state.session.sync.sent.len();
    tap(&mut rt, "push-hide-content");
    assert!(
        rt.state.session.sync.sent[before_retry..].iter().any(|c| matches!(
            c,
            Command::Call { kind: WsRequestType::PushSubscribe, payload, .. }
                if payload["hideContent"] == json!(false)
        )),
        "tapping unconfirmed checkbox retries the requested hideContent value"
    );
}

#[test]
fn push_rate_limited_keeps_confirmation_reconnect_preserves_in_flight_and_reply_keeps_sent_endpoint()
{
    let store = Arc::new(MemoryStore::default());
    let mut s = web_state();
    s.push.store = store.clone();
    s.push.env.permission = PermissionState::Granted;
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-1", "Studio")),
        ..Default::default()
    }));
    subscribe_current_host(&mut s, "sub-42", "https://push.example/ep-1");
    assert_eq!(s.push.confirmed_hide_content, Some(true));

    // 1. PUSH_RATE_LIMITED is a definite pre-write rejection: keeps confirmed true.
    let before_rl = s.session.sync.sent.len();
    s.push_set_hide_content(false);
    let rl_call = match &s.session.sync.sent[before_rl] {
        Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    s.apply(Output::Reply {
        call: rl_call,
        result: Err(WsError {
            code: "PUSH_RATE_LIMITED".into(),
            message: "Too many push requests".into(),
            details: None,
        }),
    });
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(s.push.hide_content);
    assert!(s.push.displayed_hide_content());

    // 2. Same-host reconnect while a privacy update is in flight preserves desired choice,
    // and reply stores the sent endpoint even if active_subscription rotated mid-flight.
    let before_change = s.session.sync.sent.len();
    s.push_set_hide_content(false);
    let change_call = match &s.session.sync.sent[before_change] {
        Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    let mut rotated = sample_subscription();
    rotated.endpoint = "https://push.example/ep-rotated".into();
    s.push.active_subscription = Some(ActiveSubscription {
        subscription: rotated,
        origin: "https://troupe.example".into(),
        application_server_key: None,
    });
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-1", "Studio")),
        ..Default::default()
    }));
    assert!(!s.push.hide_content, "same-host reconnect preserves in-flight choice");
    s.apply(Output::Reply { call: change_call, result: Ok(Some(json!({ "id": "sub-42" }))) });
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert_eq!(
        read_subscription_for_host(store.as_ref(), "host-1").map(|r| r.endpoint),
        Some("https://push.example/ep-1".into())
    );
}

#[test]
fn storage_write_failure_surfaces_error_instead_of_silently_ignoring() {
    let store = Arc::new(MemoryStore::default());
    let mut s = web_state();
    s.push.store = store.clone();
    store.set_fail_writes(true);

    // Unsubscribed local preference write failure surfaces error.
    s.push_set_hide_content(false);
    assert_eq!(
        s.push.error.as_deref(),
        Some("Could not save notification privacy preference: QuotaExceededError")
    );
    assert_eq!(load_hide_content_for_host(store.as_ref(), Some("host-1")), None);

    // Subscribe succeeds on host, but localStorage write fails -> surfaces persistence warning.
    s.push.error = None;
    subscribe_current_host(&mut s, "sub-42", "https://push.example/sub/abc");
    assert_eq!(s.push.confirmed_hide_content, Some(false));
    assert_eq!(
        s.push.error.as_deref(),
        Some("Could not save push preferences locally: QuotaExceededError")
    );
}

// ---------------------------------------------------------------------------
// Finding 6: Failed browser-subscribe kickoff recovers from Subscribing
// ---------------------------------------------------------------------------

#[test]
fn failed_browser_subscribe_kickoff_resets_busy_and_allows_retry() {
    bridge::reset_test_counters();
    bridge::set_subscribe_kickoff_fails(true);

    let mut s = web_state();
    s.push.env.permission = PermissionState::Granted;
    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Subscribing);
    let config_call = match &s.session.sync.sent[0] {
        Command::Call { call, kind: WsRequestType::PushConfig, .. } => *call,
        other => panic!("expected push.config, got {other:?}"),
    };

    s.apply(Output::Reply {
        call: config_call,
        result: Ok(Some(json!({ "publicKey": "vapid-pub-1", "supported": true }))),
    });
    assert_eq!(s.push.busy, PushBusy::Idle);
    assert_eq!(s.push_status(), PushStatus::Off);
    assert_eq!(s.push.pending_vapid_key, None);
    assert_eq!(
        s.push.error.as_deref(),
        Some("Could not start browser push subscription. Reload the page and try again.")
    );

    // Once the bridge recovers, toggling again retries push.config cleanly.
    bridge::set_subscribe_kickoff_fails(false);
    s.push_toggle();
    assert_eq!(s.push_status(), PushStatus::Subscribing);
    assert_eq!(s.push.error, None);
    assert_eq!(s.session.sync.sent.len(), 2);
}

// ---------------------------------------------------------------------------
// Round 2 Findings 3, 4, 5, 6 and Standing Order 34
// ---------------------------------------------------------------------------

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "troupe-rune-push-{label}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn cold_offline_deep_link_hydrates_and_opens_chat_from_persistent_cache() {
    let dir = unique_temp_dir("cold-cache");
    let cache = Arc::new(NativeChatCacheStore::for_dir(dir.clone()));
    let store = Arc::new(MemoryStore::default());

    // 1. Online session on host-1 persists chat s1 to the durable cache, then exits.
    {
        let mut online = web_state();
        online.push.store = store.clone();
        online.push.chat_cache = cache.clone();
        online.apply(Output::Authenticated(AuthenticatedReply {
            host: Some(auth_host("host-1", "Studio")),
            ..Default::default()
        }));
        let session = json!({
            "id": "s1",
            "agentId": "claude",
            "status": "active",
            "title": "Release train",
            "activeTurn": false,
            "openTurnId": null,
            "projectId": "p-a"
        });
        online
            .session.chat
            .acp
            .sessions
            .insert("s1".into(), serde_json::from_value(session).expect("valid session"));
        let msg = json!({
            "id": "m1",
            "role": "agent",
            "blocks": [{ "type": "text", "text": "Deployed cleanly" }],
            "streaming": false,
            "timestamp": 1700000001000.0
        });
        online.session.chat.acp.messages.insert(
            "s1".into(),
            vec![serde_json::from_value(msg).expect("valid message")],
        );
        online.persist_offline_cached_chat("s1");
    }

    // 2. Brand-new cold offline State (empty sessions, chats.is_loaded == false, workspace unready).
    let mut cold = State::default();
    cold.push.env = web_env();
    cold.push.store = store;
    cold.push.chat_cache = cache.clone();
    cold.session.remote_host = None;
    cold.session.status = Status::HostOffline;
    cold.now = 10.0;
    assert!(cold.session.chat.acp.sessions.is_empty());
    assert!(!cold.session.chats.is_loaded);
    assert!(!cold.session.workspace.ready);

    // Cold deep link hydrates s1 from the persistent cache, marks it display-ready, and opens it.
    cold.push_deep_link_start("?host=host-1&chat=s1");
    assert!(cold.session.chats.is_loaded);
    assert!(cold.session.chat.loaded.contains("s1"), "hydrated chat must be marked display-ready");
    assert_eq!(
        cold.session.chat.acp.sessions.get("s1").and_then(|s| s.title.as_deref()),
        Some("Release train")
    );
    assert_eq!(cold.session.chat.acp.messages.get("s1").map(Vec::len), Some(1));
    assert_eq!(cold.new_chat.quick, Some(QuickView::Chat("s1".into())));

    // Persisted JSON uses React SessionPayload `metadata.id`, and Rune hydrates React-written rows too.
    let saved_raw = cache.get_json("host-1", "s1").expect("persisted snapshot");
    let saved_json: serde_json::Value = serde_json::from_str(&saved_raw).expect("valid json");
    assert_eq!(saved_json["metadata"]["id"], json!("s1"));
    assert_eq!(saved_json["metadata"]["title"], json!("Release train"));
    assert_eq!(saved_json["metadata"]["messageCount"], json!(1));
    assert_eq!(saved_json["metadata"]["status"], json!("closed"));

    // A chat listed during a connected session (in chats.list) but never opened (!chat.loaded)
    // still hydrates its persisted React-formatted snapshot when offline.
    cache
        .put_json(
            "host-1",
            "s-react",
            &json!({
                "metadata": {
                    "id": "s-react",
                    "agentId": "claude",
                    "title": "From React Cache",
                    "cwd": "/repo",
                    "projectId": "p-a",
                    "createdAt": 1700000000000.0,
                    "lastActivityAt": 1700000002000.0,
                    "messageCount": 1,
                    "status": "closed"
                },
                "messages": [{
                    "id": "m-r1",
                    "role": "agent",
                    "blocks": [{ "type": "text", "text": "Hello from React snapshot" }],
                    "streaming": false,
                    "timestamp": 1700000002000.0
                }]
            })
            .to_string(),
        )
        .expect("seed react snapshot");
    cold.session.chats.list_mut().push(model::chats::Chat {
        session_id: "s-react".into(),
        project_id: Some("p-a".into()),
        title: "From React Cache".into(),
        last_activity_at: 1700000002000.0,
        cwd: Some("/repo".into()),
        created_at: 1700000000000.0,
        kind: None,
        discovered: false,
        model_name: None,
        model_id: None,
        worktree_path: None,
        worktree_branch: None,
        started_by: None,
        continued_from: None,
        title_source: None,
        absorbed: Vec::new(),
    });
    assert!(!cold.session.chat.loaded.contains("s-react"));
    cold.new_chat.quick = None;
    cold.push_deep_link_start("?host=host-1&chat=s-react");
    assert!(cold.session.chat.loaded.contains("s-react"));
    assert_eq!(cold.session.chat.acp.messages.get("s-react").map(Vec::len), Some(1));
    assert_eq!(cold.new_chat.quick, Some(QuickView::Chat("s-react".into())));

    // Deleting a chat removes its persistent snapshot so offline deep link can no longer hydrate it.
    let mut deleter = web_state();
    deleter.push.chat_cache = cache.clone();
    deleter.session.remote_host = Some(saved_host("host-1", "https://troupe.example"));
    deleter.remove_offline_cached_chat("s1");
    assert_eq!(cache.get_json("host-1", "s1"), None);

    // An uncached chat stays PendingHost without fabricating a session.
    cold.new_chat.quick = None;
    cold.push_deep_link_start("?host=host-1&chat=s-missing");
    assert_eq!(cold.new_chat.quick, None);
    assert!(!cold.session.chat.acp.sessions.contains_key("s-missing"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cold_online_deep_link_waits_for_connect_and_opens_live_chat() {
    let dir = unique_temp_dir("cold-online");
    let cache = Arc::new(NativeChatCacheStore::for_dir(dir.clone()));
    let store = Arc::new(MemoryStore::default());
    cache
        .put_json(
            "host-1",
            "s1",
            &json!({
                "metadata": {
                    "id": "s1",
                    "agentId": "claude",
                    "title": "Release train",
                    "projectId": "p-a",
                    "createdAt": 1700000000000.0,
                    "lastActivityAt": 1700000001000.0,
                    "messageCount": 1,
                    "status": "closed"
                },
                "messages": [{
                    "id": "m1",
                    "role": "agent",
                    "blocks": [{ "type": "text", "text": "Deployed cleanly" }],
                    "streaming": false,
                    "timestamp": 1700000001000.0
                }]
            })
            .to_string(),
        )
        .expect("seed cached snapshot");

    // A cold launch parses the link before `connect`, so the link state is the boot `Stopped`.
    let mut cold = State::default();
    cold.push.env = web_env();
    cold.push.store = store;
    cold.push.chat_cache = cache.clone();
    cold.session.remote_host = None;
    cold.session.status = Status::Stopped;
    cold.now = 10.0;
    assert_eq!(cold.session.status, Status::Stopped, "State::default() is pre-connect");

    // The cached chat exists, but the pre-connect state must not be treated as offline: the link
    // stays pending, nothing hydrates, and the offline quick view is never applied.
    cold.push_deep_link_start("?host=host-1&chat=s1");
    assert!(cold.new_chat.quick.is_none(), "must not open the cached quick view before connect");
    assert!(!cold.session.chat.acp.sessions.contains_key("s1"), "must not hydrate before connect");
    assert!(!cold.session.chats.is_loaded);
    let pending = cold.push.pending_deep_link.as_ref().expect("link waits for connect");
    assert!(!pending.offline_fallback_applied);

    // The bounded tick also leaves a pre-connect link pending.
    let (changed, _) = cold.deep_link_tick(10.0);
    assert!(!changed);
    assert!(cold.new_chat.quick.is_none());

    // The connect attempt succeeds: the same link now resolves to the live workspace chat.
    cold.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-1", "Studio")),
        ..Default::default()
    }));
    assert!(cold.session.remote_host.is_some(), "the connect attempt authenticated the host");
    assert_eq!(cold.session.chat_route.pending.as_deref(), Some("s1"));
    assert_eq!(cold.route, crate::Route::Workspace);
    assert!(cold.new_chat.quick.is_none(), "live open must not use the cached quick view");
    assert!(
        cold.push
            .pending_deep_link
            .as_ref()
            .is_none_or(|pending| !pending.offline_fallback_applied),
        "offline_fallback_applied stays false on the live open path"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn browser_unsubscribe_wire_distinguishes_skipped_from_false_failure() {
    assert_eq!(parse_unsubscribe_wire(r#"{"ok":true,"unsubscribed":false,"skipped":true}"#), Ok(()));
    assert_eq!(parse_unsubscribe_wire(r#"{"ok":true,"unsubscribed":true,"skipped":false}"#), Ok(()));
    assert_eq!(
        parse_unsubscribe_wire(r#"{"ok":true,"unsubscribed":false,"skipped":false}"#),
        Err("Browser refused to remove the push subscription.".into())
    );
    assert_eq!(
        parse_unsubscribe_wire(
            r#"{"ok":false,"unsubscribed":false,"skipped":false,"message":"Browser refused to remove the push subscription."}"#
        ),
        Err("Browser refused to remove the push subscription.".into())
    );
    assert_eq!(
        parse_unsubscribe_wire("not-json"),
        Err("Could not clean up browser push subscription".into())
    );
}

#[test]
fn native_file_store_writes_atomically_with_owner_only_permissions_and_rejects_symlinks() {
    let dir = unique_temp_dir("native-prefs");
    let path = dir.join("remote").join("push-prefs.json");
    let store = NativeFileStore::for_path(path.clone());

    store.set_item("troupe.push.hideContent", "false").expect("initial atomic write");
    assert_eq!(store.get_item("troupe.push.hideContent").as_deref(), Some("false"));
    store.set_item("troupe.push.hideContent", "true").expect("atomic overwrite");
    assert_eq!(store.get_item("troupe.push.hideContent").as_deref(), Some("true"));

    // No leftover temp files remain beside the target.
    let parent = path.parent().expect("parent dir");
    let leftovers: Vec<String> = std::fs::read_dir(parent)
        .expect("read parent")
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert_eq!(leftovers, Vec::<String>::new());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file_mode = std::fs::metadata(&path).expect("file meta").permissions().mode() & 0o777;
        let dir_mode = std::fs::metadata(parent).expect("dir meta").permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o600);
        assert_eq!(dir_mode, 0o700);

        // Refuses to write through a symlink target.
        let link = parent.join("symlink-prefs.json");
        std::os::unix::fs::symlink(&path, &link).expect("create symlink");
        let symlink_store = NativeFileStore::for_path(link);
        let err = symlink_store.set_item("k", "v").expect_err("must reject symlink target");
        assert!(err.contains("symlink"), "unexpected error: {err}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn host_validation_errors_are_definite_prewrite_rejections_while_storage_stays_ambiguous() {
    let mut s = web_state();
    s.push.env.permission = PermissionState::Granted;
    subscribe_current_host(&mut s, "sub-42", "https://push.example/ep-1");
    assert_eq!(s.push.confirmed_hide_content, Some(true));

    for code in [
        "PUSH_INVALID",
        "PUSH_TOO_LARGE",
        "PUSH_INVALID_ENDPOINT",
        "PUSH_INVALID_P256DH",
        "PUSH_INVALID_AUTH",
        "PUSH_INVALID_ORIGIN",
        "PUSH_INVALID_EXPIRATION",
        "AUTH_UNAVAILABLE",
    ] {
        let before = s.session.sync.sent.len();
        s.push_set_hide_content(false);
        let call = match &s.session.sync.sent[before] {
            Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
            other => panic!("expected push.subscribe for {code}, got {other:?}"),
        };
        s.apply(Output::Reply {
            call,
            result: Err(WsError {
                code: code.into(),
                message: format!("Rejected {code}"),
                details: None,
            }),
        });
        assert_eq!(s.push.confirmed_hide_content, Some(true), "{code} must keep confirmed true");
        assert!(s.push.hide_content, "{code} must revert desired to confirmed true");
        assert!(s.push.displayed_hide_content(), "{code} must keep UI checked");
    }

    // PUSH_STORAGE remains ambiguous and clears confirmation.
    let before = s.session.sync.sent.len();
    s.push_set_hide_content(false);
    let call = match &s.session.sync.sent[before] {
        Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
        other => panic!("expected push.subscribe for PUSH_STORAGE, got {other:?}"),
    };
    s.apply(Output::Reply {
        call,
        result: Err(WsError {
            code: "PUSH_STORAGE".into(),
            message: "disk write failed".into(),
            details: None,
        }),
    });
    assert_eq!(s.push.confirmed_hide_content, None);
    assert!(!s.push.displayed_hide_content());
}

#[test]
fn cross_host_different_vapid_key_prompts_move_confirm_and_supersedes_old_host_on_confirm() {
    bridge::reset_test_counters();
    let store = Arc::new(MemoryStore::default());

    // Host A ("Alpha") owns the browser endpoint with VAPID key `vapid-key-a`.
    write_subscription(
        store.as_ref(),
        &StoredPushSubscription {
            host_id: "host-a".into(),
            id: "sub-a".into(),
            endpoint: "https://push.example/ep-a".into(),
            hide_content: true,
            public_key: Some("vapid-key-a".into()),
            host_name: Some("Alpha".into()),
            superseded_by_host_id: None,
            superseded_by_host_name: None,
        },
    )
    .expect("seed host-a record");

    // Host B ("Beta") loads in the same browser with Alpha's subscription active.
    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.permission = PermissionState::Granted;
    s.push.approval = DeviceApproval::Approved;
    s.push.store = store.clone();
    s.session.remote_host = Some(SavedHost {
        id: "host-b".into(),
        display_name: "Beta".into(),
        ..saved_host("host-b", "https://troupe.example")
    });
    s.first_run.remote_policy = Some("unrestricted".into());

    let mut sub_a = sample_subscription();
    sub_a.endpoint = "https://push.example/ep-a".into();
    s.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: sub_a,
        origin: "https://troupe.example".into(),
        application_server_key: Some("vapid-key-a".into()),
    })));
    assert_eq!(s.push_status(), PushStatus::Off);
    assert_eq!(
        s.push.active_other_host,
        Some(PushHostRef { host_id: "host-a".into(), host_name: "Alpha".into() })
    );

    // Open Preferences -> Notifications first (real user flow): shows Alpha info notice.
    let mut rt = open_preferences(s);
    assert!(shows(
        &rt,
        "Push notifications are on for Alpha in this browser. Turn on to move push notifications here."
    ));

    // User toggles On on Host B; host replies with DIFFERENT VAPID key `vapid-key-b`.
    let before = rt.state.session.sync.sent.len();
    rt.update_if(|s, _| {
        s.push_toggle();
        true
    });
    let config_call = match &rt.state.session.sync.sent[before] {
        Command::Call { call, kind: WsRequestType::PushConfig, .. } => *call,
        other => panic!("expected push.config, got {other:?}"),
    };
    rt.update_if(|s, _| {
        s.apply(Output::Reply {
            call: config_call,
            result: Ok(Some(json!({ "publicKey": "vapid-key-b", "supported": true }))),
        });
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);

    // Must open explicit move confirmation dialog and NOT replace browser sub yet.
    assert_eq!(rt.state.push_status(), PushStatus::Off);
    assert!(rt.state.overlays.is_open(PUSH_MOVE_CONFIRM));
    assert_eq!(bridge::last_subscribe_replace_endpoint(), None);
    assert!(shows(&rt, "Move push notifications here?"));
    assert!(shows(
        &rt,
        "Push notifications are on for Alpha in this browser. Move push notifications here? This turns off push notifications for Alpha on this browser."
    ));
    assert!(shows(&rt, "Move push here"));

    // Cancelling leaves Host B Off and Alpha unsuperseded.
    rt.update_if(|s, _| {
        s.push_cancel_move();
        true
    });
    assert!(!rt.state.overlays.is_open(PUSH_MOVE_CONFIRM));
    assert_eq!(rt.state.push_status(), PushStatus::Off);
    assert_eq!(
        read_subscription_for_host(store.as_ref(), "host-a")
            .and_then(|r| r.superseded_by_host_id),
        None
    );

    // Toggling again opens the confirm dialog; confirming "Move push here" replaces the sub
    // (`replace_existing == true`) and supersedes Alpha's stored record.
    let before_again = rt.state.session.sync.sent.len();
    rt.update_if(|s, _| {
        s.push_toggle();
        true
    });
    let config_call_2 = match &rt.state.session.sync.sent[before_again] {
        Command::Call { call, kind: WsRequestType::PushConfig, .. } => *call,
        other => panic!("expected second push.config, got {other:?}"),
    };
    rt.update_if(|s, _| {
        s.apply(Output::Reply {
            call: config_call_2,
            result: Ok(Some(json!({ "publicKey": "vapid-key-b", "supported": true }))),
        });
        true
    });
    assert!(rt.state.overlays.is_open(PUSH_MOVE_CONFIRM));

    rt.update_if(|s, _| {
        s.push_confirm_move();
        true
    });
    assert!(!rt.state.overlays.is_open(PUSH_MOVE_CONFIRM));
    assert_eq!(rt.state.push_status(), PushStatus::Subscribing);
    assert_eq!(
        bridge::last_subscribe_replace_endpoint(),
        Some(Some("https://push.example/ep-a".into()))
    );

    let mut sub_b = sample_subscription();
    sub_b.endpoint = "https://push.example/ep-b".into();
    let before_sub = rt.state.session.sync.sent.len();
    rt.state.push_browser_subscribed(sub_b, "https://troupe.example".into());
    let sub_call = match &rt.state.session.sync.sent[before_sub] {
        Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    rt.state.apply(Output::Reply { call: sub_call, result: Ok(Some(json!({ "id": "sub-b" }))) });
    assert_eq!(rt.state.push_status(), PushStatus::On);

    // Alpha's record is marked superseded by Beta, and re-authenticating Alpha shows Off + superseded copy.
    let alpha_record = read_subscription_for_host(store.as_ref(), "host-a").expect("alpha record");
    assert_eq!(alpha_record.superseded_by_host_id.as_deref(), Some("host-b"));
    assert_eq!(alpha_record.superseded_by_host_name.as_deref(), Some("Beta"));

    let mut host_a = web_state();
    host_a.push.store = store;
    host_a.session.remote_host = None;
    host_a.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-a", "Alpha")),
        ..Default::default()
    }));
    assert_eq!(host_a.push_status(), PushStatus::Off);
    assert_eq!(
        host_a.push.superseded_by,
        Some(PushHostRef { host_id: "host-b".into(), host_name: "Beta".into() })
    );
}

#[test]
fn same_vapid_key_hosts_share_browser_subscription_without_move_confirm() {
    bridge::reset_test_counters();
    let store = Arc::new(MemoryStore::default());

    write_subscription(
        store.as_ref(),
        &StoredPushSubscription {
            host_id: "host-a".into(),
            id: "sub-a".into(),
            endpoint: "https://push.example/ep-shared".into(),
            hide_content: true,
            public_key: Some("vapid-shared".into()),
            host_name: Some("Alpha".into()),
            superseded_by_host_id: None,
            superseded_by_host_name: None,
        },
    )
    .expect("seed host-a");

    let mut host_b = web_state();
    host_b.push.store = store.clone();
    host_b.push.env.permission = PermissionState::Granted;
    host_b.session.remote_host = Some(saved_host("host-b", "https://troupe.example"));
    let mut shared = sample_subscription();
    shared.endpoint = "https://push.example/ep-shared".into();
    host_b.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: shared,
        origin: "https://troupe.example".into(),
        application_server_key: Some("vapid-shared".into()),
    })));

    // Same VAPID key proceeds directly without move confirmation and without replacing the sub.
    host_b.push_toggle();
    let config_call = match &host_b.session.sync.sent[0] {
        Command::Call { call, kind: WsRequestType::PushConfig, .. } => *call,
        other => panic!("expected push.config, got {other:?}"),
    };
    host_b.apply(Output::Reply {
        call: config_call,
        result: Ok(Some(json!({ "publicKey": "vapid-shared", "supported": true }))),
    });
    assert!(!host_b.overlays.is_open(PUSH_MOVE_CONFIRM));
    assert_eq!(host_b.push.pending_move_confirm, None);
    assert_eq!(host_b.push_status(), PushStatus::Subscribing);
    assert_eq!(bridge::last_subscribe_replace_endpoint(), Some(None));
    assert_eq!(
        read_subscription_for_host(store.as_ref(), "host-a")
            .and_then(|r| r.superseded_by_host_id),
        None
    );
}

#[test]
fn multi_owner_move_warns_all_owners_closing_preferences_blocks_invisible_dialog_and_partial_move_supersedes()
{
    bridge::reset_test_counters();
    let store = Arc::new(MemoryStore::default());
    for (id, name) in [("host-a", "Alpha"), ("host-b", "Beta")] {
        write_subscription(
            store.as_ref(),
            &StoredPushSubscription {
                host_id: id.into(),
                id: format!("sub-{id}"),
                endpoint: "https://push.example/ep-shared".into(),
                hide_content: true,
                public_key: Some("vapid-ab".into()),
                host_name: Some(name.into()),
                superseded_by_host_id: None,
                superseded_by_host_name: None,
            },
        )
        .expect("seed shared owner");
    }

    let mut s = loaded();
    s.push.env = web_env();
    s.push.env.permission = PermissionState::Granted;
    s.push.approval = DeviceApproval::Approved;
    s.push.store = store.clone();
    s.session.remote_host = Some(SavedHost {
        id: "host-c".into(),
        display_name: "Gamma".into(),
        ..saved_host("host-c", "https://troupe.example")
    });
    s.first_run.remote_policy = Some("unrestricted".into());
    let mut shared = sample_subscription();
    shared.endpoint = "https://push.example/ep-shared".into();
    s.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: shared,
        origin: "https://troupe.example".into(),
        application_server_key: Some("vapid-ab".into()),
    })));
    assert_eq!(
        s.push.active_other_host,
        Some(PushHostRef { host_id: "host-a".into(), host_name: "Alpha and Beta".into() })
    );

    // 1. Closing Preferences before push.config replies must NOT open an invisible overlay.
    let mut rt = open_preferences(s);
    let before = rt.state.session.sync.sent.len();
    rt.update_if(|s, _| {
        s.push_toggle();
        true
    });
    let late_call = match &rt.state.session.sync.sent[before] {
        Command::Call { call, kind: WsRequestType::PushConfig, .. } => *call,
        other => panic!("expected push.config, got {other:?}"),
    };
    rt.update_if(|s, _| {
        s.close_settings();
        s.apply(Output::Reply {
            call: late_call,
            result: Ok(Some(json!({ "publicKey": "vapid-c", "supported": true }))),
        });
        true
    });
    assert!(!rt.state.overlays.is_open(PUSH_MOVE_CONFIRM));
    assert_eq!(rt.state.push.pending_move_confirm, None);
    assert_eq!(rt.state.push.busy, PushBusy::Idle);

    // 2. Partial move failure (unsubscribe succeeded, subscribe threw) clears active_subscription
    // and supersedes both prior owners so the next toggle does not re-prompt for ep-shared.
    rt.update_if(|s, _| {
        s.push.busy = PushBusy::Subscribing;
        s.push.replace_other_host_endpoint = Some("https://push.example/ep-shared".into());
        s.push
            .inbox
            .lock()
            .unwrap()
            .push(crate::push_state::BridgeEvent::Subscribed(Err((
                "subscribe_failed_after_unsubscribe".into(),
                "push service unavailable".into(),
                Some("https://push.example/ep-shared".into()),
            ))));
        s.push_tick(5.0);
        true
    });
    assert_eq!(rt.state.push.active_subscription, None);
    assert_eq!(rt.state.push.active_other_host, None);
    assert_eq!(
        read_subscription_for_host(store.as_ref(), "host-a")
            .and_then(|r| r.superseded_by_host_id),
        Some("host-c".into())
    );
    assert_eq!(
        read_subscription_for_host(store.as_ref(), "host-b")
            .and_then(|r| r.superseded_by_host_id),
        Some("host-c".into())
    );
}
