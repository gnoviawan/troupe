use serde_json::json;
use troupe_protocol::ws::{DeviceAccess, DeviceApproval, WsError, WsEvent, WsEventType, WsRequestType};

use super::*;

#[test]
fn typed_commands_encode_exact_methods_and_payloads() {
    assert_eq!(
        pairing_create_command(1, DeviceAccess::FullControl),
        Command::Call {
            call: 1,
            kind: WsRequestType::PairingCreate,
            payload: json!({ "access": "full-control" }),
            ledgered: false,
        }
    );
    assert_eq!(
        devices_list_command(2),
        Command::Call {
            call: 2,
            kind: WsRequestType::DevicesList,
            payload: json!({}),
            ledgered: false,
        }
    );
    assert_eq!(
        devices_approve_command(3, "dev-1", "482913", DeviceAccess::ViewOnly),
        Command::Call {
            call: 3,
            kind: WsRequestType::DevicesApprove,
            payload: json!({
                "deviceId": "dev-1",
                "approvalCode": "482913",
                "access": "view-only",
            }),
            ledgered: false,
        }
    );
    assert_eq!(
        devices_reject_command(4, "dev-2"),
        Command::Call {
            call: 4,
            kind: WsRequestType::DevicesReject,
            payload: json!({ "deviceId": "dev-2" }),
            ledgered: false,
        }
    );
    assert_eq!(
        devices_revoke_command(5, "dev-3"),
        Command::Call {
            call: 5,
            kind: WsRequestType::DevicesRevoke,
            payload: json!({ "deviceId": "dev-3" }),
            ledgered: false,
        }
    );
}

#[test]
fn typed_decoders_parse_replies_and_preserve_errors() {
    let pairing = decode_pairing_create_reply(Ok(Some(json!({
        "url": "https://host.example/#pair=secret&host=h1&key=fp",
        "expiresAt": 1_700_000_120_000_u64,
    }))))
    .unwrap();
    assert_eq!(pairing.url, "https://host.example/#pair=secret&host=h1&key=fp");
    assert_eq!(pairing.expires_at, 1_700_000_120_000);

    let list = decode_devices_list_reply(Ok(Some(json!([
        {
            "id": "dev-1",
            "name": "Phone",
            "platform": "iOS",
            "firstSeen": 1000,
            "lastSeen": 2000,
            "access": "full-control",
            "approval": "pending",
            "revoked": false
        }
    ]))))
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "dev-1");
    assert_eq!(list[0].approval, DeviceApproval::Pending);

    let approved = decode_devices_approve_reply(Ok(Some(json!({
        "id": "dev-1",
        "name": "Phone",
        "platform": "iOS",
        "firstSeen": 1000,
        "lastSeen": 2000,
        "access": "full-control",
        "approval": "approved",
        "revoked": false
    }))))
    .unwrap();
    assert_eq!(approved.approval, DeviceApproval::Approved);

    let rejected = decode_devices_reject_reply(Ok(Some(json!({
        "deviceId": "dev-2",
        "rejected": true,
    }))))
    .unwrap();
    assert_eq!(rejected.device_id, "dev-2");

    let revoked = decode_devices_revoke_reply(Ok(Some(json!({
        "deviceId": "dev-3",
        "revoked": true,
    }))))
    .unwrap();
    assert_eq!(revoked.device_id, "dev-3");

    let err = WsError {
        code: "REMOTE_POLICY_OFF".into(),
        message: "off".into(),
        details: None,
    };
    assert_eq!(decode_pairing_create_reply(Err(err.clone())).unwrap_err(), err);
}

#[test]
fn decodes_live_device_trust_events_and_ignores_session_scoped_ones() {
    let paired = decode_device_trust_event(&WsEvent {
        sid: None,
        seq: 0,
        kind: WsEventType::DevicePaired,
        payload: json!({
            "device": {
                "id": "dev-p",
                "name": "Tablet",
                "platform": "iPadOS",
                "firstSeen": 1000,
                "lastSeen": 2000,
                "access": "view-only",
                "approval": "pending",
                "revoked": false
            },
            "approvalCode": "654321"
        }),
    });
    match paired {
        Some(DeviceTrustEvent::Paired(ev)) => {
            assert_eq!(ev.device.id, "dev-p");
            assert_eq!(ev.approval_code.as_deref(), Some("654321"));
        }
        other => panic!("expected paired event, got {other:?}"),
    }

    let approved = decode_device_trust_event(&WsEvent {
        sid: None,
        seq: 0,
        kind: WsEventType::DeviceApproved,
        payload: json!({ "deviceId": "dev-p", "access": "view-only" }),
    });
    assert!(matches!(approved, Some(DeviceTrustEvent::Approved(ev)) if ev.device_id == "dev-p"));

    let revoked = decode_device_trust_event(&WsEvent {
        sid: None,
        seq: 0,
        kind: WsEventType::DeviceRevoked,
        payload: json!({ "deviceId": "dev-p" }),
    });
    assert!(matches!(revoked, Some(DeviceTrustEvent::Revoked(ev)) if ev.device_id == "dev-p"));

    let enrolled = decode_device_trust_event(&WsEvent {
        sid: None,
        seq: 0,
        kind: WsEventType::DeviceEnrolled,
        payload: json!({
            "deviceId": "dev-n",
            "name": "Pixel 9",
            "platform": "Android",
            "access": "full-control",
            "approval": "approved"
        }),
    });
    match enrolled {
        Some(DeviceTrustEvent::Enrolled(ev)) => {
            assert_eq!((ev.device_id.as_str(), ev.name.as_str(), ev.platform.as_str()), ("dev-n", "Pixel 9", "Android"));
        }
        other => panic!("expected enrolled event, got {other:?}"),
    }

    let ignored = decode_device_trust_event(&WsEvent {
        sid: Some("session-1".into()),
        seq: 1,
        kind: WsEventType::DeviceRevoked,
        payload: json!({ "deviceId": "dev-p" }),
    });
    assert!(ignored.is_none());
}

#[test]
fn set_access_command_and_reply_round_trip() {
    assert_eq!(
        devices_set_access_command(6, "dev-4", DeviceAccess::FullControl),
        Command::Call {
            call: 6,
            kind: WsRequestType::DevicesSetAccess,
            payload: json!({ "deviceId": "dev-4", "access": "full-control" }),
            ledgered: false,
        }
    );
    let device = decode_devices_set_access_reply(Ok(Some(json!({
        "id": "dev-4",
        "name": "Phone",
        "platform": "iOS",
        "firstSeen": 1000,
        "lastSeen": 2000,
        "access": "full-control",
        "approval": "approved",
        "revoked": false
    }))))
    .unwrap();
    assert_eq!(device.access, DeviceAccess::FullControl);
    assert_eq!(device.approval, DeviceApproval::Approved);
    let refused = decode_devices_set_access_reply(Err(WsError {
        code: "REMOTE_POLICY_VIEW_ONLY".into(),
        message: "Limited to view-only by your administrator".into(),
        details: None,
    }))
    .unwrap_err();
    assert_eq!(refused.code, "REMOTE_POLICY_VIEW_ONLY");
}

#[test]
fn request_changes_command_and_reply_round_trip() {
    assert_eq!(
        devices_request_changes_command(7),
        Command::Call {
            call: 7,
            kind: WsRequestType::DevicesRequestChanges,
            payload: json!({}),
            ledgered: false,
        }
    );
    let reply = decode_devices_request_changes_reply(Ok(Some(json!({
        "deviceId": "dev-c",
        "approvalCode": "482913"
    }))))
    .unwrap();
    assert_eq!(reply.device_id, "dev-c");
    assert_eq!(reply.approval_code, "482913");
    let refused = decode_devices_request_changes_reply(Err(WsError {
        code: "PAIRING_PENDING_LIMIT".into(),
        message: "too many devices are waiting for approval".into(),
        details: None,
    }))
    .unwrap_err();
    assert_eq!(refused.code, "PAIRING_PENDING_LIMIT");
    assert_eq!(
        decode_devices_request_changes_reply(Ok(None)).unwrap_err().code,
        "bad_reply"
    );
}
