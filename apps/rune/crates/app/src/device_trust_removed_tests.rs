//! Removed devices in Remote access → Devices (#2983): revoked and denied devices wait behind the
//! card's History link (build contract 2026-12-18); Restore sends `devices.restore`, Delete
//! confirms then sends `devices.forget`.

use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::device_trust_removed::FORGET_CONFIRM;
use crate::device_trust_tests::{calls_of, desktop_about, last_call_of, reply_err, reply_ok, shows};
use crate::tests::{present, tap};

const NOW_MS: u64 = 1_700_000_000_000;

fn device(id: &str, name: &str, approval: &str, revoked: bool, origin: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "platform": "windows",
        "firstSeen": NOW_MS - 600_000,
        "lastSeen": NOW_MS - 120_000,
        "access": "full-control",
        "approval": approval,
        "revoked": revoked,
        "origin": origin,
    })
}

fn devices_page(list: Value) -> Runtime<State> {
    let mut rt = desktop_about();
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(&mut rt, call, list);
    rt
}

fn with_removed() -> Runtime<State> {
    devices_page(json!([
        device("dev-live", "Studio iPad", "approved", false, "paired"),
        device("dev-revoked", "HOME desktop", "approved", true, "connect"),
        device("dev-denied", "Unknown phone", "rejected", false, "connect"),
        device("dev-old-link", "Kitchen iPad", "approved", true, "compat"),
    ]))
}

/// Scroll a removed row's button into the page: denied devices sort above revoked ones, so a
/// revoked row can sit below the 2600 pt window, where a tap hits nothing.
fn tap_revealed(rt: &mut Runtime<State>, key: &str) {
    rt.update_if(|_, tx| {
        tx.scroll_into_view_in(crate::settings_search::PAGE_SCROLL, key);
        true
    });
    for _ in 0..8 {
        rt.frame(0.05);
    }
    tap(rt, key);
}

#[test]
fn removed_and_denied_devices_wait_behind_the_history_link() {
    let mut rt = with_removed();
    assert!(present(&rt, "device-row-dev-live"));
    assert!(present(&rt, "remote-access-devices-history"));
    assert!(shows(&rt, "History: 3 removed devices"));
    assert!(!present(&rt, "removed-device-row-dev-revoked"), "hidden at first");

    tap(&mut rt, "remote-access-devices-history");
    assert!(!present(&rt, "remote-access-devices-history"), "the link goes once pressed");
    assert!(shows(&rt, "They can't connect. Restore one to let it back in as view only, or delete it."));
    assert!(present(&rt, "removed-device-row-dev-revoked"));
    assert!(shows(&rt, "HOME desktop"));
    assert!(shows(&rt, "Removed"));
    assert!(shows(&rt, "Denied"));
    // A revoked signed device restores; a denied one or an old access link does not.
    assert!(present(&rt, "removed-device-restore-dev-revoked"));
    assert!(!present(&rt, "removed-device-restore-dev-denied"));
    assert!(!present(&rt, "removed-device-restore-dev-old-link"));
    assert!(present(&rt, "removed-device-delete-dev-old-link"));
    // Removed devices never get an active row.
    assert!(!present(&rt, "device-row-dev-revoked"));
}

#[test]
fn restore_sends_devices_restore_and_refreshes_the_list() {
    let mut rt = with_removed();
    tap(&mut rt, "remote-access-devices-history");
    let lists = calls_of(&rt, WsRequestType::DevicesList).len();
    tap_revealed(&mut rt, "removed-device-restore-dev-revoked");
    let (call, payload) = last_call_of(&rt, WsRequestType::DevicesRestore).expect("devices.restore sent");
    assert_eq!(payload, json!({ "deviceId": "dev-revoked" }));
    let mut restored = device("dev-revoked", "HOME desktop", "approved", false, "connect");
    restored["access"] = json!("view-only");
    reply_ok(&mut rt, call, restored);
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), lists + 1, "the list reloads");
}

#[test]
fn a_refused_restore_shows_the_error_on_its_row() {
    let mut rt = with_removed();
    tap(&mut rt, "remote-access-devices-history");
    tap_revealed(&mut rt, "removed-device-restore-dev-revoked");
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesRestore).unwrap();
    reply_err(&mut rt, call, "AUTH_UNAVAILABLE", "device registry unavailable");
    assert!(rt.state.device_trust.list.action_error.as_ref().is_some_and(|(id, _)| id == "dev-revoked"));
    assert!(!rt.state.device_trust.list.is_busy("dev-revoked"));
}

#[test]
fn delete_asks_first_then_sends_devices_forget() {
    let mut rt = with_removed();
    tap(&mut rt, "remote-access-devices-history");
    tap(&mut rt, "removed-device-delete-dev-denied");
    assert!(rt.state.overlays.is_open(FORGET_CONFIRM));
    assert!(shows(&rt, "Delete Unknown phone?"));
    assert!(shows(&rt, "It disappears from this list and stays blocked. To let it back in, pair it again with a new code."));
    assert!(calls_of(&rt, WsRequestType::DevicesForget).is_empty(), "nothing sent before confirming");

    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(FORGET_CONFIRM));
    assert!(calls_of(&rt, WsRequestType::DevicesForget).is_empty());

    tap(&mut rt, "removed-device-delete-dev-denied");
    tap(&mut rt, "confirm");
    let (call, payload) = last_call_of(&rt, WsRequestType::DevicesForget).expect("devices.forget sent");
    assert_eq!(payload, json!({ "deviceId": "dev-denied" }));
    reply_ok(&mut rt, call, json!({ "deviceId": "dev-denied", "forgotten": true }));
    assert!(!rt.state.overlays.is_open(FORGET_CONFIRM));
    assert!(rt.state.device_trust.forget_target.is_none());
}

#[test]
fn no_history_link_when_nothing_was_removed() {
    let rt = devices_page(json!([device("dev-live", "Studio iPad", "approved", false, "paired")]));
    assert!(present(&rt, "device-row-dev-live"));
    assert!(!present(&rt, "remote-access-devices-history"));
}

#[test]
fn a_removed_device_that_was_pending_or_denied_offers_delete_but_not_restore() {
    let mut rt = devices_page(json!([
        device("dev-live", "Studio iPad", "approved", false, "paired"),
        device("dev-removed-pending", "Waiting phone", "pending", true, "connect"),
        device("dev-removed-denied", "Refused phone", "rejected", true, "connect"),
    ]));
    tap(&mut rt, "remote-access-devices-history");
    for id in ["dev-removed-pending", "dev-removed-denied"] {
        assert!(present(&rt, &format!("removed-device-row-{id}")));
        assert!(!present(&rt, &format!("removed-device-restore-{id}")));
        assert!(present(&rt, &format!("removed-device-delete-{id}")));
    }
}

#[test]
fn only_removed_devices_show_the_history_link_and_no_empty_state() {
    let rt = devices_page(json!([device("dev-revoked", "HOME desktop", "approved", true, "connect")]));
    assert!(shows(&rt, "History: 1 removed devices"));
    assert!(!present(&rt, "device-trust-empty"));
    assert!(!shows(&rt, "No devices yet"));
}
