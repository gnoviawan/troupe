//! `allow_device` (React `allowDevice`): approve as View only, then raise to Full control; a
//! failed raise leaves the device approved as View only with the row error showing.

use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::device_trust_tests::{calls_of, desktop_about, last_call_of, reply_err, reply_ok, shows};

const NOW_MS: u64 = 1_700_000_000_000;

fn phone(approval: &str, access: &str) -> Value {
    json!({
        "id": "dev-phone",
        "name": "Safari on iPhone",
        "platform": "iOS",
        "firstSeen": NOW_MS - 10_000,
        "lastSeen": NOW_MS - 5_000,
        "access": access,
        "approval": approval,
        "revoked": false
    })
}

/// Remote access open on the host with one pending phone whose `device.paired` code arrived.
fn host_with_pending_phone() -> Runtime<State> {
    let mut rt = desktop_about();
    rt.update_if(|s, _| {
        s.apply(Output::Event(WsEvent {
            sid: None,
            seq: 0,
            kind: WsEventType::DevicePaired,
            payload: json!({ "device": phone("pending", "view-only"), "approvalCode": "482913" }),
        }));
        true
    });
    let (list, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list");
    reply_ok(&mut rt, list, json!([phone("pending", "view-only")]));
    rt
}

fn allow(rt: &mut Runtime<State>, access: DeviceAccess) {
    rt.update_if(move |s, _| {
        s.allow_device("dev-phone", access);
        true
    });
}

/// Answer the latest `devices.list` with the phone as the host now has it.
fn list_shows(rt: &mut Runtime<State>, approval: &str, access: &str) {
    let (list, _) = last_call_of(rt, WsRequestType::DevicesList).expect("devices.list");
    reply_ok(rt, list, json!([phone(approval, access)]));
}

fn row_access(rt: &Runtime<State>) -> DeviceAccess {
    rt.state.device_trust.list.devices.iter().find(|d| d.id == "dev-phone").expect("the row").access
}

#[test]
fn allow_full_control_approves_as_view_only_then_raises_the_device() {
    let mut rt = host_with_pending_phone();
    allow(&mut rt, DeviceAccess::FullControl);

    let (approve, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    assert_eq!(payload, json!({ "deviceId": "dev-phone", "approvalCode": "482913", "access": "view-only" }));
    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty(), "the raise waits for the approval");

    reply_ok(&mut rt, approve, phone("approved", "view-only"));
    let (raise, payload) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access");
    assert_eq!(payload, json!({ "deviceId": "dev-phone", "access": "full-control" }));

    reply_ok(&mut rt, raise, phone("approved", "full-control"));
    list_shows(&mut rt, "approved", "full-control");
    assert_eq!(row_access(&rt), DeviceAccess::FullControl);
    assert!(rt.state.device_trust.list.action_error.is_none());
    assert!(!rt.state.device_trust.list.is_busy("dev-phone"));
}

#[test]
fn allow_view_only_approves_and_changes_nothing_else() {
    let mut rt = host_with_pending_phone();
    allow(&mut rt, DeviceAccess::ViewOnly);

    let (approve, payload) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    assert_eq!(payload["access"], json!("view-only"));
    reply_ok(&mut rt, approve, phone("approved", "view-only"));
    list_shows(&mut rt, "approved", "view-only");

    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty());
    assert_eq!(row_access(&rt), DeviceAccess::ViewOnly);
    assert!(!rt.state.device_trust.list.is_busy("dev-phone"));
}

#[test]
fn a_failed_raise_leaves_the_device_approved_as_view_only_and_shows_the_error() {
    let mut rt = host_with_pending_phone();
    allow(&mut rt, DeviceAccess::FullControl);
    let (approve, _) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");
    reply_ok(&mut rt, approve, phone("approved", "view-only"));
    let (raise, _) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access");

    reply_err(&mut rt, raise, "INTERNAL", "set_access failed");
    list_shows(&mut rt, "approved", "view-only");

    assert_eq!(row_access(&rt), DeviceAccess::ViewOnly);
    let row = rt.state.device_trust.list.devices.iter().find(|d| d.id == "dev-phone").expect("the row");
    assert_eq!(row.approval, troupe_protocol::ws::DeviceApproval::Approved);
    assert_eq!(
        rt.state.device_trust.list.action_error,
        Some(("dev-phone".to_owned(), model::device_trust::copy::DEVICES_ACTION_ERROR))
    );
    assert!(shows(&rt, model::device_trust::copy::DEVICES_ACTION_ERROR), "the row shows the error");
}

#[test]
fn a_refused_approval_shows_the_error_and_never_raises() {
    let mut rt = host_with_pending_phone();
    allow(&mut rt, DeviceAccess::FullControl);
    let (approve, _) = last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve");

    reply_err(&mut rt, approve, "DEVICE_APPROVAL_CODE_INVALID", "bad code");

    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty());
    assert_eq!(
        rt.state.device_trust.list.action_error.as_ref().map(|(_, m)| *m),
        Some(model::device_trust::copy::APPROVAL_CODE_INVALID)
    );
}

#[test]
fn without_a_six_digit_code_nothing_is_sent() {
    let mut rt = desktop_about();
    let (list, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list");
    reply_ok(&mut rt, list, json!([phone("pending", "view-only")]));
    allow(&mut rt, DeviceAccess::FullControl);
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty());
}
