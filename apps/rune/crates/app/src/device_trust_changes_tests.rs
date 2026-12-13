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
    assert!(present(&rt, "remote-access-request-dev-connect"));
    assert!(shows(&rt, "Pixel 8 wants to make changes"));
    assert!(shows(&rt, "Check that Pixel 8 shows"));
    assert!(shows(&rt, "482 913"));
    // The device keeps its normal, approved row meanwhile.
    assert!(present(&rt, "device-row-dev-connect"));

    tap(&mut rt, "device-approve-dev-connect");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(
        payload,
        json!({ "deviceId": "dev-connect", "approvalCode": "482913", "access": "full-control" })
    );
}

#[test]
fn host_deny_sends_devices_reject() {
    let mut rt = host_with_request(true);
    tap(&mut rt, "device-reject-dev-connect");
    let (_, payload) = last_call_of(&rt, WsRequestType::DevicesReject).expect("devices.reject sent");
    assert_eq!(payload, json!({ "deviceId": "dev-connect" }));
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty());
}

#[test]
fn host_asks_for_the_code_shown_on_the_device_when_it_missed_the_event() {
    let mut rt = host_with_request(false);
    assert!(present(&rt, "device-manual-code-dev-connect"));
    tap(&mut rt, "device-approve-dev-connect");
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty(), "no code, no approval");
    rt.update_if(|s, _| {
        s.device_trust.manual_codes.insert("dev-connect".into(), rune::TextEdit::new("105377"));
        true
    });
    settle(&mut rt);
    tap(&mut rt, "device-approve-dev-connect");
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
        // An approved view-only Troupe Connect device with no open request.
        can_request_changes: access == DeviceAccess::ViewOnly && !changes_requested,
        ..Default::default()
    }
}

fn authenticate(rt: &mut rune::Runtime<State>, reply: AuthenticatedReply) {
    rt.update_if(|s, _| {
        s.apply(Output::Authenticated(reply));
        true
    });
    settle(rt);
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
    assert!(shows(&rt, "View only for now · approve this code on another device to make changes"));
    assert!(shows(&rt, "482 913"));
    // A headless owner gets the CLI line with the raw code; backticks draw as inline code.
    assert!(shows(&rt, "Or run troupe-server devices approve --code 482913 on the computer."));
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
fn a_reconnect_keeps_the_code_on_screen_and_takes_a_renewed_one() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    authenticate(&mut rt, device_reply(DeviceAccess::ViewOnly, true, Some("482913")));
    // A reconnect replies `changesRequested` without a code: the code stays
    // on screen while the host is asked again.
    authenticate(&mut rt, device_reply(DeviceAccess::ViewOnly, true, None));
    assert!(shows(&rt, "482 913"));
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesRequestChanges).expect("the code is checked again");
    reply_ok(&mut rt, call, json!({ "deviceId": "dev-connect", "approvalCode": "730118" }));
    assert!(shows(&rt, "730 118"));
}

#[test]
fn a_refused_fetch_shows_why_and_offers_make_changes_again() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    authenticate(&mut rt, device_reply(DeviceAccess::ViewOnly, true, None));
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesRequestChanges).unwrap();
    reply_err(&mut rt, call, "PAIRING_PENDING_LIMIT", "too many devices are waiting for approval");
    assert!(present(&rt, "device-changes-banner"));
    assert!(!present(&rt, "device-changes-banner-code"));
    assert!(shows(&rt, "Too many devices are waiting for HOME. Try again later."));
    assert!(present(&rt, "device-changes-ask"));
}

#[test]
fn a_view_only_connect_device_offers_make_changes_and_shows_the_code() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    authenticate(&mut rt, device_reply(DeviceAccess::ViewOnly, false, None));
    assert!(present(&rt, "device-changes-banner"));
    assert!(shows(&rt, "View only on HOME"));
    assert!(!present(&rt, "device-changes-headless"), "no CLI line without a code");
    assert!(calls_of(&rt, WsRequestType::DevicesRequestChanges).is_empty(), "it asks only on demand");

    tap(&mut rt, "device-changes-ask");
    let (call, payload) = last_call_of(&rt, WsRequestType::DevicesRequestChanges).expect("devices.request_changes sent");
    assert_eq!(payload, json!({}));
    assert!(shows(&rt, "Asking HOME…"));
    assert!(!present(&rt, "device-changes-ask"));
    reply_ok(&mut rt, call, json!({ "deviceId": "dev-connect", "approvalCode": "482913" }));
    assert!(shows(&rt, "View only for now · approve this code on another device to make changes"));
    assert!(shows(&rt, "482 913"));
}

#[test]
fn a_view_only_computer_is_explained_without_make_changes() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    authenticate(&mut rt, device_reply(DeviceAccess::ViewOnly, false, None));
    tap(&mut rt, "device-changes-ask");
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesRequestChanges).unwrap();
    reply_err(&mut rt, call, "DEVICE_CHANGES_HOST_VIEW_ONLY", "this computer lets devices view only");
    assert!(shows(&rt, "HOME lets devices view only. Change it on HOME in Settings > Remote access."));
    assert!(!present(&rt, "device-changes-ask"));
}

#[test]
fn a_denial_offers_make_changes_to_try_again_later() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    authenticate(&mut rt, device_reply(DeviceAccess::ViewOnly, false, None));
    tap(&mut rt, "device-changes-ask");
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesRequestChanges).unwrap();
    reply_err(&mut rt, call, "DEVICE_CHANGES_DENIED", "declined");
    assert!(shows(&rt, "HOME said no for now. Try again in a few minutes."));
    assert!(present(&rt, "device-changes-ask"));
}

#[test]
fn a_paired_view_only_device_shows_nothing() {
    let mut rt = runtime_with(loaded(), (1280.0, 900.0));
    let paired = AuthenticatedReply { can_request_changes: false, ..device_reply(DeviceAccess::ViewOnly, false, None) };
    authenticate(&mut rt, paired);
    assert!(!present(&rt, "device-changes-banner"));
    assert!(calls_of(&rt, WsRequestType::DevicesRequestChanges).is_empty());
}
