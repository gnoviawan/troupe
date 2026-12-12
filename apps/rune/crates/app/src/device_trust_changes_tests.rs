//! Requests to make changes: Row B on the host and THIS device's view-only line.

use client::ws::{AuthenticatedReply, Output};
use serde_json::json;
use troupe_protocol::ws::{AuthDevice, AuthHost, DeviceAccess, DeviceApproval, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::device_trust_tests::{calls_of, desktop_about, last_call_of, reply_err, reply_ok, settle, shows};
use crate::tests::{loaded, present, runtime_with, tap};

const NOW_MS: u64 = 1_700_000_000_000;

fn connect_viewer() -> serde_json::Value {
    json!({
        "id": "dev-connect",
        "name": "Pixel 8",
        "platform": "Android",
        "firstSeen": NOW_MS - 60_000,
        "lastSeen": NOW_MS - 10_000,
        "access": "view-only",
        "approval": "approved",
        "revoked": false,
        "origin": "connect",
        "changesRequested": true
    })
}

fn host_with_request(live_code: bool) -> rune::Runtime<State> {
    let mut rt = desktop_about();
    if live_code {
        rt.update_if(|s, _| {
            s.apply(Output::Event(WsEvent {
                sid: None,
                seq: 0,
                kind: WsEventType::DevicePaired,
                payload: json!({ "device": connect_viewer(), "approvalCode": "482913" }),
            }));
            true
        });
    }
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(&mut rt, list_call, json!([connect_viewer()]));
    rt
}

#[test]
fn host_shows_the_request_with_its_code_and_approve_grants_full_control() {
    let mut rt = host_with_request(true);
    assert!(present(&rt, "change-request-dev-connect"));
    assert!(shows(&rt, "Pixel 8 wants to make changes"));
    assert!(shows(&rt, "Check that Pixel 8 shows"));
    assert!(shows(&rt, "482 913"));
    // The device keeps its normal, approved row meanwhile.
    assert!(present(&rt, "device-row-dev-connect"));

    tap(&mut rt, "change-request-approve-dev-connect");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(
        payload,
        json!({ "deviceId": "dev-connect", "approvalCode": "482913", "access": "full-control" })
    );
}

#[test]
fn host_deny_sends_devices_reject() {
    let mut rt = host_with_request(true);
    tap(&mut rt, "change-request-deny-dev-connect");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesReject).expect("devices.reject sent");
    assert_eq!(payload, json!({ "deviceId": "dev-connect" }));
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty());
}

#[test]
fn host_asks_for_the_code_shown_on_the_device_when_it_missed_the_event() {
    let mut rt = host_with_request(false);
    assert!(present(&rt, "change-request-manual-code-dev-connect"));
    tap(&mut rt, "change-request-approve-dev-connect");
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty(), "no code, no approval");
    rt.update_if(|s, _| {
        s.device_trust.manual_codes.insert("dev-connect".into(), rune::TextEdit::new("105377"));
        true
    });
    settle(&mut rt);
    tap(&mut rt, "change-request-approve-dev-connect");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(
        payload,
        json!({ "deviceId": "dev-connect", "approvalCode": "105377", "access": "full-control" })
    );
}

fn device_reply(access: DeviceAccess, changes_requested: bool, code: Option<&str>) -> AuthenticatedReply {
    AuthenticatedReply {
        host: Some(AuthHost {
            id: "host-1".into(),
            public_spki: "spki".into(),
            display_name: "HOME".into(),
            generation: 1,
        }),
        device: Some(AuthDevice { id: "dev-connect".into(), approval: DeviceApproval::Approved, access }),
        changes_requested,
        changes_code: code.map(str::to_owned),
        ..Default::default()
    }
}

#[test]
fn device_shows_view_only_for_now_with_its_code_then_toasts_once_approved() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    rt.update_if(|s, _| {
        s.apply(Output::Authenticated(device_reply(DeviceAccess::ViewOnly, true, Some("482913"))));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "device-changes-banner"));
    assert!(shows(&rt, "View only for now · show this code to make changes"));
    assert!(shows(&rt, "482 913"));
    assert!(calls_of(&rt, WsRequestType::DevicesRequestChanges).is_empty(), "the reply carried the code");

    rt.update_if(|s, _| {
        s.apply(Output::Authenticated(device_reply(DeviceAccess::FullControl, false, None)));
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, "device-changes-banner"));
    assert!(crate::settings_troupe_connect_tests::toast_titles(&rt.state)
        .contains(&"You can make changes on HOME now.".to_owned()));
}

#[test]
fn device_fetches_a_fresh_code_after_a_sign_in_that_carried_none() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    rt.update_if(|s, _| {
        s.apply(Output::Authenticated(device_reply(DeviceAccess::ViewOnly, true, None)));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "device-changes-banner"));
    assert!(!present(&rt, "device-changes-banner-code"));
    let (call, payload) =
        last_call_of(&rt, WsRequestType::DevicesRequestChanges).expect("devices.request_changes sent");
    assert_eq!(payload, json!({}));
    reply_ok(&mut rt, call, json!({ "deviceId": "dev-connect", "approvalCode": "105377" }));
    assert!(shows(&rt, "105 377"));
}

#[test]
fn a_failed_fetch_keeps_the_view_only_line_without_a_code() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    rt.update_if(|s, _| {
        s.apply(Output::Authenticated(device_reply(DeviceAccess::ViewOnly, true, None)));
        true
    });
    settle(&mut rt);
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesRequestChanges).unwrap();
    reply_err(&mut rt, call, "PAIRING_PENDING_LIMIT", "too many devices are waiting for approval");
    assert!(present(&rt, "device-changes-banner"));
    assert!(!present(&rt, "device-changes-banner-code"));
}

#[test]
fn a_view_only_device_that_is_not_asking_shows_nothing() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    rt.update_if(|s, _| {
        s.apply(Output::Authenticated(device_reply(DeviceAccess::ViewOnly, false, None)));
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, "device-changes-banner"));
    assert!(calls_of(&rt, WsRequestType::DevicesRequestChanges).is_empty());
}
