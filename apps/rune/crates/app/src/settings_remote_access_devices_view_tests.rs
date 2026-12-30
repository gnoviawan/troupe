//! Remote access → Devices (build contract 2026-12-18): devices grouped into one card, one row
//! for the stale ones and one for the old access link ones, the History link, join requests with
//! their three answers, and the "{n} active" count.

use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::device_trust_tests::{calls_of, host_config, last_call_of, reply_err, reply_ok, settle};
use crate::settings_remote_access_tests::{label_of, shows, top};
use crate::tests::{loaded, present, runtime_with, tap};

const NOW_MS: u64 = 1_700_000_000_000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn device(id: &str, approval: &str, revoked: bool, seen_days_ago: u64) -> Value {
    json!({
        "id": id,
        "name": format!("{id} phone"),
        "platform": "iOS",
        "firstSeen": NOW_MS - 90 * DAY_MS,
        "lastSeen": NOW_MS - seen_days_ago * DAY_MS - 60_000,
        "access": "full-control",
        "approval": approval,
        "revoked": revoked,
        "origin": "connect"
    })
}

fn old_link(id: &str) -> Value {
    let mut d = device(id, "approved", false, 1);
    d["origin"] = json!("compat");
    d["compat"] = json!(true);
    d
}

/// Remote access open on this desktop with `setup` applied first and `list` as the device list.
fn devices_page(setup: impl FnOnce(&mut State), list: Value) -> Runtime<State> {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(NOW_MS);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(host_config());
    s.about.host_allows_writes = true;
    s.troupe_connect.notice_host_writes = Some(true);
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 3200.0));
    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_remote_access::PAGE));
        true
    });
    settle(&mut rt);
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(&mut rt, call, list);
    rt
}

/// Two active devices (this one first), five not seen in 30 days, four removed and one denied.
fn crowded() -> Runtime<State> {
    let mut list = vec![device("older", "approved", false, 3), device("me", "approved", false, 10)];
    list.extend((1..=5).map(|i| device(&format!("stale-{i}"), "approved", false, 30 + i)));
    list.extend((1..=4).map(|i| device(&format!("gone-{i}"), "approved", true, i)));
    list.push(device("denied", "rejected", false, 1));
    devices_page(|s| s.device_trust.list.current_device_id = Some("me".into()), Value::Array(list))
}

#[test]
fn a_crowded_host_shows_one_stale_row_and_one_history_link_not_a_row_each() {
    let rt = crowded();
    assert!(present(&rt, "device-row-me") && present(&rt, "device-row-older"));
    assert!(top(&rt, "device-row-me") < top(&rt, "device-row-older"), "this device first");
    assert!(shows(&rt, "This device"));
    assert_eq!(label_of(&rt, "remote-access-devices-history").as_deref(), Some("History: 5 removed devices"));
    assert!(shows(&rt, "5 devices not seen in 30 days"));
    for id in ["stale-1", "gone-1", "denied"] {
        assert!(!present(&rt, &format!("device-row-{id}")), "{id} has no row of its own");
        assert!(!present(&rt, &format!("removed-device-row-{id}")), "{id} waits behind History");
    }
    assert!(top(&rt, "device-row-older") < top(&rt, "remote-access-devices-stale"));
    assert!(top(&rt, "remote-access-devices-stale") < top(&rt, "remote-access-devices-history"));
    assert!(shows(&rt, "2 active"), "the count beside the title");
    assert!(!present(&rt, "device-trust-empty"));
    assert!(!present(&rt, model::remote_access::anchor::ADD_DEVICE), "no header button: Connect a device is the hero's");
}

#[test]
fn show_lists_the_stale_devices_and_goes_away_for_this_visit() {
    let mut rt = crowded();
    tap(&mut rt, "remote-access-devices-stale-show");
    assert!(!present(&rt, "remote-access-devices-stale-show"));
    for i in 1..=5 {
        assert!(present(&rt, &format!("device-row-stale-{i}")));
    }
    assert!(present(&rt, "remote-access-devices-stale-remove-all"), "Remove all stays");

    // Leaving the page folds them again.
    rt.update_if(|s, _| {
        s.close_settings();
        s.open_settings(Some(crate::settings_remote_access::PAGE));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "remote-access-devices-stale-show"));
    assert!(!present(&rt, "device-row-stale-1"));
}

/// The Remove all confirm's overlay key.
const STALE_CONFIRM: &str = "remote-access-stale-confirm";

fn revoked_ids(rt: &Runtime<State>) -> Vec<String> {
    let mut ids: Vec<String> = calls_of(rt, WsRequestType::DevicesRevoke)
        .into_iter()
        .map(|(_, payload)| payload["deviceId"].as_str().unwrap_or_default().to_owned())
        .collect();
    ids.sort();
    ids
}

#[test]
fn remove_all_asks_first_then_revokes_each_stale_device() {
    let mut rt = crowded();
    assert_eq!(label_of(&rt, "remote-access-devices-stale-remove-all").as_deref(), Some("Remove all 5"));
    tap(&mut rt, "remote-access-devices-stale-remove-all");
    assert!(rt.state.overlays.is_open(STALE_CONFIRM));
    assert!(shows(&rt, "Remove all 5?"));
    assert!(shows(&rt, "They can't connect. Restore one to let it back in as view only, or delete it."));
    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(STALE_CONFIRM));
    assert!(revoked_ids(&rt).is_empty(), "nothing goes before the confirm");

    tap(&mut rt, "remote-access-devices-stale-remove-all");
    tap(&mut rt, "confirm");
    assert!(!rt.state.overlays.is_open(STALE_CONFIRM));
    assert_eq!(revoked_ids(&rt), (1..=5).map(|i| format!("stale-{i}")).collect::<Vec<_>>());
}

#[test]
fn a_device_that_failed_to_go_stays_beside_remove_all_with_why() {
    let mut rt = crowded();
    tap(&mut rt, "remote-access-devices-stale-remove-all");
    tap(&mut rt, "confirm");
    let calls = calls_of(&rt, WsRequestType::DevicesRevoke);
    assert_eq!(calls.len(), 5);
    for (call, payload) in calls {
        if payload["deviceId"] == json!("stale-1") {
            reply_err(&mut rt, call, "INTERNAL", "disk full");
        } else {
            reply_ok(&mut rt, call, json!({ "deviceId": payload["deviceId"], "revoked": true }));
        }
    }
    let mut list = vec![device("older", "approved", false, 3), device("me", "approved", false, 10), device("stale-1", "approved", false, 31)];
    list.extend((2..=5).map(|i| device(&format!("stale-{i}"), "approved", true, 30 + i)));
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list after the removals");
    reply_ok(&mut rt, call, Value::Array(list));
    assert!(shows(&rt, "1 devices not seen in 30 days"));
    assert!(present(&rt, "remote-access-devices-stale-error"));
    assert!(shows(&rt, model::device_trust::copy::DEVICES_ACTION_ERROR));
    assert_eq!(label_of(&rt, "remote-access-devices-stale-remove-all").as_deref(), Some("Remove all 1"));
}

#[test]
fn a_device_not_seen_in_30_days_that_asks_is_listed_with_its_request() {
    let mut changes = device("changes", "approved", false, 45);
    changes["access"] = json!("view-only");
    changes["changesRequested"] = json!(true);
    let list = json!([device("older", "approved", false, 3), device("asking", "pending", false, 40), changes, device("old", "approved", false, 31)]);
    let mut rt = devices_page(|_| {}, list);
    assert!(present(&rt, "remote-access-request-asking"), "the join request shows without Show");
    assert!(shows(&rt, "asking phone wants to join. It should show"));
    assert!(shows(&rt, "changes phone wants to make changes"));
    assert!(shows(&rt, "1 devices not seen in 30 days"));
    tap(&mut rt, "remote-access-devices-stale-remove-all");
    tap(&mut rt, "confirm");
    assert_eq!(revoked_ids(&rt), vec!["old".to_owned()]);
}

#[test]
fn history_lists_the_removed_devices_with_restore() {
    let mut rt = crowded();
    tap(&mut rt, "remote-access-devices-history");
    assert!(!present(&rt, "remote-access-devices-history"), "the link goes once pressed");
    assert!(shows(&rt, "They can't connect. Restore one to let it back in as view only, or delete it."));
    for i in 1..=4 {
        assert!(present(&rt, &format!("removed-device-row-gone-{i}")));
    }
    assert!(present(&rt, "removed-device-row-denied"));
    assert!(present(&rt, "removed-device-restore-gone-1"));
    assert!(!present(&rt, "removed-device-restore-denied"), "a denied device pairs again instead");
}

#[test]
fn old_access_link_devices_share_one_row_with_rotate_token_on_the_host() {
    let lan = |s: &mut State| s.about.tunnel.lan.read_status(&json!({ "lan": null }));
    let list = json!([device("phone", "approved", false, 1), old_link("token-a"), old_link("token-b")]);
    let mut rt = devices_page(lan, list.clone());
    assert!(shows(&rt, "2 devices still use an old access link"));
    assert!(shows(&rt, "They can join again until you rotate the server token. Devices you approved stay connected."));
    assert!(!present(&rt, "device-row-token-a"));
    assert_eq!(label_of(&rt, "remote-access-rotate-token").as_deref(), Some("Rotate token"));

    tap(&mut rt, "remote-access-rotate-token");
    let (call, payload) = last_call_of(&rt, WsRequestType::ListenersRotateToken).expect("listeners_rotate_token sent");
    assert_eq!(payload, json!({}));
    assert!(rt.state.remote_access.rotation.saving);
    reply_err(&mut rt, call, "LISTENERS_FAILED", "the token file is read-only");
    assert!(present(&rt, "remote-access-rotate-token-error"));
    assert!(shows(&rt, "the token file is read-only"));

    tap(&mut rt, "remote-access-rotate-token");
    assert!(!present(&rt, "remote-access-rotate-token-error"), "trying again clears it");
    let (call, _) = last_call_of(&rt, WsRequestType::ListenersRotateToken).unwrap();
    let lists = calls_of(&rt, WsRequestType::DevicesList).len();
    reply_ok(&mut rt, call, json!({ "remoteWrites": true, "lan": null }));
    assert!(!rt.state.remote_access.rotation.saving);
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), lists + 1, "the devices read again");

    // A client that does not reach the host's listeners shows the row without the button.
    let rt = devices_page(|_| {}, list);
    assert!(present(&rt, "remote-access-devices-legacy"));
    assert!(!present(&rt, "remote-access-rotate-token"));
}

/// A device asking to join, with the live code its `device.paired` event carried.
fn asking(rt: &mut Runtime<State>, id: &str, code: &str) {
    let payload = json!({ "device": device(id, "pending", false, 0), "approvalCode": code });
    rt.update_if(move |s, _| {
        s.apply(client::ws::Output::Event(WsEvent { sid: None, seq: 0, kind: WsEventType::DevicePaired, payload: payload.clone() }));
        true
    });
    settle(rt);
}

#[test]
fn a_join_request_allows_full_control_view_only_or_denies() {
    let list = json!([device("full", "pending", false, 0), device("view", "pending", false, 0), device("deny", "pending", false, 0)]);
    let mut rt = devices_page(|_| {}, list);
    asking(&mut rt, "full", "482913");
    asking(&mut rt, "view", "105377");
    assert!(shows(&rt, "full phone wants to join. It should show"));
    assert!(shows(&rt, "482 913"));
    assert!(shows(&rt, "0 active"), "a request is not active yet");

    // Allow, full control: approve as view only, then raise.
    tap(&mut rt, "device-allow-full-full");
    let (call, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(payload, json!({ "deviceId": "full", "approvalCode": "482913", "access": "view-only" }));
    let mut approved = device("full", "approved", false, 0);
    approved["access"] = json!("view-only");
    reply_ok(&mut rt, call, approved);
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access sent");
    assert_eq!(payload, json!({ "deviceId": "full", "access": "full-control" }));

    // View only: approve, nothing more.
    tap(&mut rt, "device-allow-view-view");
    let (call, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(payload, json!({ "deviceId": "view", "approvalCode": "105377", "access": "view-only" }));
    let mut approved = device("view", "approved", false, 0);
    approved["access"] = json!("view-only");
    reply_ok(&mut rt, call, approved);
    assert_eq!(calls_of(&rt, WsRequestType::DevicesSetAccess).len(), 1);

    // Without a code the Allow buttons wait; Deny does not.
    assert!(present(&rt, "device-manual-code-deny"));
    tap(&mut rt, "device-allow-full-deny");
    tap(&mut rt, "device-allow-view-deny");
    assert_eq!(calls_of(&rt, WsRequestType::DevicesApprove).len(), 2);
    tap(&mut rt, "device-reject-deny");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesReject).expect("devices.reject sent");
    assert_eq!(payload, json!({ "deviceId": "deny" }));
}

#[test]
fn an_administrator_view_only_policy_leaves_only_view_only_on_a_request() {
    let mut rt = devices_page(|s| s.first_run.remote_policy = Some("view-only".into()), json!([device("pad", "pending", false, 0)]));
    asking(&mut rt, "pad", "482913");
    tap(&mut rt, "device-allow-full-pad");
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty());
    tap(&mut rt, "device-allow-view-pad");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(payload["access"], json!("view-only"));
}

#[test]
fn no_devices_at_all_shows_the_empty_state() {
    let rt = devices_page(|_| {}, json!([]));
    assert!(present(&rt, "device-trust-empty"));
    assert!(shows(&rt, "No devices yet"));
    assert!(!present(&rt, "remote-access-devices-stale"));
    assert!(!present(&rt, "remote-access-devices-legacy"));
    assert!(!present(&rt, "remote-access-devices-history"));
}

#[test]
fn ask_before_a_new_device_joins_leads_the_card() {
    let rt = devices_page(|_| {}, json!([device("phone", "approved", false, 1)]));
    assert!(shows(&rt, "Ask before a new device joins"));
    assert!(shows(&rt, "You pick Full control or View only when you allow it. Signing in with your GitHub isn't enough on its own."));
    assert!(top(&rt, model::remote_access::anchor::DEVICE_APPROVAL) < top(&rt, "device-row-phone"));
}
