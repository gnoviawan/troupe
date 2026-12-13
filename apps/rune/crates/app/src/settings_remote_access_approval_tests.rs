//! Remote access → Devices: "Require approval for new devices" reads and writes the host
//! setting like "Let my devices make changes", and `device.enrolled` raises the new-device
//! notice whose Revoke sends `devices.revoke` (1:1 with React `DevicesGroup` and
//! `use-new-device-notice`).

use client::http::HttpError;
use client::ws::Output;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::{WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::device_trust_tests::{calls_of, last_call_of, reply_err, reply_ok, shows};
use crate::settings_remote_access::PAGE;
use crate::settings_troupe_connect::ConnectFetch;
use crate::tests::{loaded, present, runtime_with, tap};

fn redraw(rt: &mut Runtime<State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

/// Remote access open on this desktop's own host, with `setup` applied first.
fn page(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(crate::device_trust_tests::host_config());
    setup(&mut s);
    let mut rt = runtime_with(s, (1280.0, 2600.0));
    rt.update_if(|s, _| {
        s.open_settings(Some(PAGE));
        true
    });
    redraw(&mut rt);
    rt
}

fn read_reply(rt: &mut Runtime<State>, data: serde_json::Value) {
    let tag = rt
        .state
        .troupe_connect
        .sent
        .iter()
        .rev()
        .find_map(|(tag, _)| {
            matches!(tag, ConnectFetch::DeviceApproval { .. }).then(|| tag.clone())
        })
        .expect("the setting was read");
    rt.state.troupe_connect_fetched(tag, Ok(data));
    redraw(rt);
}

fn required(rt: &Runtime<State>) -> Option<bool> {
    rt.state.remote_access.approval.required
}

fn enrolled(rt: &mut Runtime<State>, id: &str, name: &str) {
    let payload = json!({
        "deviceId": id,
        "name": name,
        "platform": "Android",
        "access": "full-control",
        "approval": "approved"
    });
    rt.update_if(move |s, _| {
        s.apply(Output::Event(WsEvent {
            sid: None,
            seq: 0,
            kind: WsEventType::DeviceEnrolled,
            payload,
        }));
        true
    });
    redraw(rt);
}

/// Press the new-device notice's `button` (`action` is Revoke, `cancel` is Dismiss).
fn press_notice(rt: &mut Runtime<State>, button: &str) {
    let id = rt
        .state
        .toasts
        .visible()
        .iter()
        .rev()
        .find(|t| t.title == "New device signed in")
        .expect("the notice")
        .id;
    tap(rt, &format!("toast{id}/{button}"));
    redraw(rt);
}

#[test]
fn the_switch_reads_the_host_setting_and_changes_it_live() {
    let mut rt = page(|_| {});
    let (_, req) = rt
        .state
        .troupe_connect
        .sent
        .iter()
        .find(|(tag, _)| matches!(tag, ConnectFetch::DeviceApproval { .. }))
        .expect("opening the page reads the setting")
        .clone();
    assert_eq!(req.path, "/server/config");
    assert!(shows(&rt, "Require approval for new devices"));
    // Backticks draw as inline code, so the words show without them.
    assert!(shows(
        &rt,
        "On: new devices wait until you approve them here or with troupe-server devices approve --code."
    ));
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-device-approval-switch");
    assert_eq!(
        rt.state.troupe_connect.sent.len(),
        before,
        "disabled until the setting is read"
    );

    read_reply(
        &mut rt,
        json!({ "config": {}, "requireDeviceApproval": false }),
    );
    assert_eq!(required(&rt), Some(false));
    tap(&mut rt, "remote-access-device-approval-switch");
    let (tag, req) = rt.state.troupe_connect.sent.last().unwrap().clone();
    assert_eq!(tag, ConnectFetch::SetDeviceApproval);
    assert_eq!(req.path, "/server/device-approval");
    assert_eq!(req.body, Some(json!({ "requireApproval": true })));

    rt.state.troupe_connect_fetched(
        ConnectFetch::SetDeviceApproval,
        Err(HttpError::Network("offline".into())),
    );
    redraw(&mut rt);
    assert!(present(&rt, "remote-access-device-approval-error"));
    assert_eq!(required(&rt), Some(false));

    tap(&mut rt, "remote-access-device-approval-switch");
    rt.state.troupe_connect_fetched(
        ConnectFetch::SetDeviceApproval,
        Ok(json!({ "requireApproval": true })),
    );
    redraw(&mut rt);
    assert!(!present(&rt, "remote-access-device-approval-error"));
    assert_eq!(required(&rt), Some(true));
}

#[test]
fn a_read_sent_before_a_change_does_not_undo_it() {
    let mut rt = page(|_| {});
    read_reply(&mut rt, json!({ "requireDeviceApproval": false }));
    let stale = ConnectFetch::DeviceApproval {
        generation: rt.state.remote_access.approval.generation,
    };
    tap(&mut rt, "remote-access-device-approval-switch");
    rt.state.troupe_connect_fetched(
        ConnectFetch::SetDeviceApproval,
        Ok(json!({ "requireApproval": true })),
    );
    rt.state
        .troupe_connect_fetched(stale, Ok(json!({ "requireDeviceApproval": false })));
    redraw(&mut rt);
    assert_eq!(required(&rt), Some(true));
}

#[test]
fn the_switch_is_host_only_and_locked_by_a_view_only_policy() {
    let mut rt = page(|s| {
        if let Some(config) = s.first_run.config.as_mut() {
            config.host_local = None;
        }
    });
    read_reply(&mut rt, json!({ "requireDeviceApproval": false }));
    assert!(present(&rt, "remote-access-device-approval-host-only"));
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-device-approval-switch");
    assert_eq!(
        rt.state.troupe_connect.sent.len(),
        before,
        "no /server/device-approval from a non-host client"
    );

    let mut rt = page(|s| s.first_run.remote_policy = Some("view-only".into()));
    read_reply(&mut rt, json!({ "requireDeviceApproval": true }));
    assert!(!present(&rt, "remote-access-device-approval-host-only"));
    let before = rt.state.troupe_connect.sent.len();
    tap(&mut rt, "remote-access-device-approval-switch");
    assert_eq!(rt.state.troupe_connect.sent.len(), before);
}

#[test]
fn a_new_device_raises_a_notice_whose_revoke_sends_devices_revoke() {
    let mut rt = page(|_| {});
    enrolled(&mut rt, "dev-new", "Pixel 9");
    assert!(shows(&rt, "New device signed in"));
    assert!(shows(&rt, "Pixel 9 · Android"));
    // It stays until pressed, and a repeat for the same device replaces it.
    let later = rt.state.now + 600.0;
    rt.state.toasts.expire(later);
    redraw(&mut rt);
    assert!(shows(&rt, "New device signed in"));
    enrolled(&mut rt, "dev-new", "Pixel 9");
    assert_eq!(
        rt.state
            .toasts
            .visible()
            .iter()
            .filter(|t| t.title == "New device signed in")
            .count(),
        1
    );

    press_notice(&mut rt, "action");
    let (call, payload) =
        last_call_of(&rt, WsRequestType::DevicesRevoke).expect("devices.revoke sent");
    assert_eq!(payload, json!({ "deviceId": "dev-new" }));
    assert!(!shows(&rt, "New device signed in"));
    reply_err(&mut rt, call, "DEVICE_MANAGEMENT_FORBIDDEN", "nope");
    redraw(&mut rt);
    assert!(shows(
        &rt,
        "Couldn't revoke Pixel 9. Remove it in Remote access."
    ));
}

#[test]
fn dismiss_closes_the_notice_and_this_devices_own_enrollment_raises_none() {
    let mut rt = page(|s| s.device_trust.list.current_device_id = Some("dev-self".into()));
    enrolled(&mut rt, "dev-self", "This phone");
    assert!(!shows(&rt, "New device signed in"));

    enrolled(&mut rt, "dev-new", "Pixel 9");
    press_notice(&mut rt, "cancel");
    assert!(!shows(&rt, "New device signed in"));
    assert!(calls_of(&rt, WsRequestType::DevicesRevoke).is_empty());

    enrolled(&mut rt, "dev-other", "iPad");
    press_notice(&mut rt, "action");
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesRevoke).expect("devices.revoke sent");
    reply_ok(
        &mut rt,
        call,
        json!({ "deviceId": "dev-other", "revoked": true }),
    );
    redraw(&mut rt);
    assert!(!shows(&rt, "Couldn't revoke"));
}

/// Fleet Open on another computer, as `troupe_connect_open_host` does before connecting.
fn open_another_computer(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.overlays.close(crate::settings_view::APP);
        s.reset_for_host_switch();
        true
    });
    redraw(rt);
}

#[test]
fn opening_another_computer_mid_change_lets_its_setting_load() {
    let mut rt = page(|_| {});
    read_reply(&mut rt, json!({ "requireDeviceApproval": false }));
    tap(&mut rt, "remote-access-device-approval-switch");
    assert_eq!(
        rt.state
            .troupe_connect
            .sent
            .last()
            .map(|(tag, _)| tag.clone()),
        Some(ConnectFetch::SetDeviceApproval)
    );

    open_another_computer(&mut rt);
    rt.update_if(|s, _| {
        s.open_settings(Some(PAGE));
        true
    });
    redraw(&mut rt);
    read_reply(&mut rt, json!({ "requireDeviceApproval": true }));
    assert_eq!(
        required(&rt),
        Some(true),
        "the new computer's setting shows"
    );
    tap(&mut rt, "remote-access-device-approval-switch");
    let (tag, req) = rt.state.troupe_connect.sent.last().unwrap().clone();
    assert_eq!(tag, ConnectFetch::SetDeviceApproval);
    assert_eq!(req.body, Some(json!({ "requireApproval": false })));
}

#[test]
fn opening_another_computer_closes_the_last_computers_notices() {
    let mut rt = page(|_| {});
    enrolled(&mut rt, "dev-new", "Pixel 9");
    let toast = rt
        .state
        .toasts
        .visible()
        .iter()
        .find(|t| t.title == "New device signed in")
        .expect("the notice")
        .id;

    open_another_computer(&mut rt);
    assert!(!shows(&rt, "New device signed in"));
    // A Revoke press already queued for the old notice reaches nothing.
    rt.update_if(move |s, _| {
        s.run_device_enrolled_revoke(toast);
        true
    });
    assert!(
        calls_of(&rt, WsRequestType::DevicesRevoke).is_empty(),
        "no devices.revoke through the new computer's connection"
    );
}
