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
use crate::push::{
    ActiveSubscription, DEEP_LINK_FALLBACK_TIMEOUT_SECS, DeepLink, DeepLinkOutcome, DeviceApproval,
    PermissionState, PushBusy, PushStatus, build_deep_link, build_saved_host_deep_link_url,
    pick_saved_host_route_url,
};
use crate::push_platform::bridge;
use crate::push_storage::{
    LAST_HOST_ID_STORAGE_KEY, PUSH_SUBSCRIPTIONS_STORAGE_KEY, PUSH_SUBSCRIPTION_STORAGE_KEY,
    StoredPushSubscription, has_other_endpoint_owner, hide_content_storage_key,
    load_hide_content_for_host, read_subscription_for_host, write_subscription,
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
    s.chat
        .acp
        .sessions
        .insert(chat_id.into(), serde_json::from_value(session).expect("valid cached session"));
}

fn subscribe_current_host(s: &mut State, sub_id: &str, endpoint: &str) {
    s.push.env.permission = PermissionState::Granted;
    let before = s.sync.sent.len();
    s.push_toggle();
    let config_call = match &s.sync.sent[before] {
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
    let sub_call = match &s.sync.sent[before + 1] {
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
    host_a.remote_host = Some(saved_host("host-a", "https://troupe.example"));
    host_a.push_set_hide_content(false);
    subscribe_current_host(&mut host_a, "sub-a", shared_endpoint);

    // Host B authenticates against the same localStorage without inheriting Host A's state.
    let mut host_b = web_state();
    host_b.push.store = shared_store.clone();
    host_b.remote_host = None;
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
    let before = host_b.sync.sent.len();
    host_b.push_toggle();
    let unsub_b = match &host_b.sync.sent[before] {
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
    let before_a = host_a.sync.sent.len();
    host_a.push_toggle();
    let unsub_a = match &host_a.sync.sent[before_a] {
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
    s.remote_host = Some(saved_host("host-a", "https://troupe.example"));
    write_subscription(
        store.as_ref(),
        &StoredPushSubscription {
            host_id: "host-a".into(),
            id: "sub-a".into(),
            endpoint: "https://push.example/host-a".into(),
            hide_content: true,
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
    assert_eq!(s.chat_route.pending.as_deref(), Some("chat-99"));
    assert_eq!(bridge::clear_query_calls(), 0, "in-place navigate does not touch address bar");

    // Host-only deep link clears any older queued chat and opens host workspace.
    let home = s.push_deep_link_receive(
        DeepLink { host_id: Some("host-1".into()), chat_id: None },
        11.0,
    );
    assert_eq!(home, DeepLinkOutcome::OpenedHostHome);
    assert_eq!(s.chat_route.pending, None);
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
    s.remote_host = None;
    s.status = Status::Connecting;
    s.now = 10.0;
    s.chats.is_loaded = true;
    s.workspace.ready = true;
    insert_cached_session(&mut s, "s1");

    s.push_deep_link_start("?host=host-1&chat=s1");
    assert_eq!(s.chat_route.pending, None);
    assert_eq!(DEEP_LINK_FALLBACK_TIMEOUT_SECS, 3.0);

    // Before 3.0s elapsed: still waiting for live host auth; next wake scheduled at 13.0s.
    let (changed_early, wake_early) = s.push_tick(12.9);
    assert!(!changed_early);
    assert_eq!(wake_early, Some(13.0));
    assert_eq!(s.chat_route.pending, None);
    assert_eq!(bridge::clear_query_calls(), 0);

    // At 3.0s elapsed: opens cached chat while keeping pending_deep_link alive until live auth.
    let (changed_due, wake_due) = s.push_tick(13.0);
    assert!(changed_due);
    assert_eq!(wake_due, None);
    assert_eq!(s.chat_route.pending.as_deref(), Some("s1"));
    assert!(s.push.pending_deep_link.is_some());
    assert_eq!(bridge::clear_query_calls(), 0, "keeps query until live auth confirms host");

    // When live auth later confirms matching host-1, pending link clears and URL query is stripped.
    s.chat_route.pending = None;
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(auth_host("host-1", "Studio")),
        ..Default::default()
    }));
    assert_eq!(s.push.pending_deep_link, None);
    assert_eq!(s.chat_route.pending, None, "does not re-open already-opened cached chat");
    assert_eq!(bridge::clear_query_calls(), 1);
}

#[test]
fn offline_deep_link_stays_pending_when_chat_list_is_not_loaded() {
    let store = Arc::new(MemoryStore::default());
    store.insert_raw(LAST_HOST_ID_STORAGE_KEY, "host-1");

    let mut s = web_state();
    s.push.store = store;
    s.remote_host = None;
    s.status = Status::HostOffline;
    s.now = 5.0;
    s.chats.is_loaded = false;
    s.workspace.ready = false;
    insert_cached_session(&mut s, "s1");

    s.push_deep_link_start("?host=host-1&chat=s1");
    assert_eq!(s.chat_route.pending, None);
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
    s.remote_host = None;
    s.status = Status::HostOffline;
    s.now = 5.0;
    insert_cached_session(&mut s, "s1");

    s.push_deep_link_start("?host=host-1&chat=s1");
    assert_eq!(s.chat_route.pending, None);
    assert!(s.push.pending_deep_link.is_some());
}

#[test]
fn saved_host_route_selection_prefers_https_hint_direct_and_navigates_on_mismatch() {
    let host_b = SavedHost {
        id: "host-b".into(),
        display_name: "Beta".into(),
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
    s.remote_host = Some(saved_host("host-a", "https://host-a.example"));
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
    assert_eq!(s.chat_route.pending, None);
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

    let sent_before = s.sync.sent.len();
    s.push_existing_discovered(Ok(Some(ActiveSubscription {
        subscription: sample_subscription(),
        origin: "https://troupe.example".into(),
    })));
    assert_eq!(s.sync.sent.len(), sent_before, "reload never auto-writes stale storage to host");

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
    s.remote_host = Some(saved_host("host-1", "https://troupe.example"));
    s.first_run.remote_policy = Some("unrestricted".into());
    subscribe_current_host(&mut s, "sub-42", "https://push.example/sub/abc");
    assert_eq!(s.push.confirmed_hide_content, Some(true));
    assert!(s.push.displayed_hide_content());

    // User unchecks hideContent; host fails with ambiguous PUSH_STORAGE (write outcome unknown).
    let before = s.sync.sent.len();
    s.push_set_hide_content(false);
    let call = match &s.sync.sent[before] {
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
    let before_retry = rt.state.sync.sent.len();
    tap(&mut rt, "push-hide-content");
    assert!(
        rt.state.sync.sent[before_retry..].iter().any(|c| matches!(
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
    let before_rl = s.sync.sent.len();
    s.push_set_hide_content(false);
    let rl_call = match &s.sync.sent[before_rl] {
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
    let before_change = s.sync.sent.len();
    s.push_set_hide_content(false);
    let change_call = match &s.sync.sent[before_change] {
        Command::Call { call, kind: WsRequestType::PushSubscribe, .. } => *call,
        other => panic!("expected push.subscribe, got {other:?}"),
    };
    let mut rotated = sample_subscription();
    rotated.endpoint = "https://push.example/ep-rotated".into();
    s.push.active_subscription =
        Some(ActiveSubscription { subscription: rotated, origin: "https://troupe.example".into() });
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
    let config_call = match &s.sync.sent[0] {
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
    assert_eq!(s.sync.sent.len(), 2);
}
