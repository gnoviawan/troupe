use client::device::DeviceSecurityState;
use client::link::Status;
use client::ws::{AuthenticatedReply, Command, Output};
use model::setup::{AuthGate, Writes};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{
    AuthDevice, DeviceAccess, DeviceApproval, WsError, WsEvent, WsEventType, WsRequestType,
};

use crate::State;
use crate::device_trust::REVOKE_CONFIRM;
use crate::first_run::Gate;
use crate::tests::{loaded, present, runtime_with, tap};

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.016);
    rt.frame(0.032);
}

fn shows(rt: &Runtime<State>, literal: &str) -> bool {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .any(|t| t.contains(literal))
}

fn open_about_runtime(state: State) -> Runtime<State> {
    let mut rt = runtime_with(state, (1280.0, 2600.0));
    rt.update_if(|s, _| {
        s.open_settings(Some("about"));
        true
    });
    settle(&mut rt);
    rt
}

fn desktop_about() -> Runtime<State> {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.remote_policy = Some("unrestricted".into());
    open_about_runtime(s)
}

fn last_call_of(rt: &Runtime<State>, kind: WsRequestType) -> Option<(u64, Value)> {
    rt.state.sync.sent.iter().rev().find_map(|cmd| match cmd {
        Command::Call {
            call,
            kind: k,
            payload,
            ..
        } if *k == kind => Some((*call, payload.clone())),
        _ => None,
    })
}

fn calls_of(rt: &Runtime<State>, kind: WsRequestType) -> Vec<(u64, Value)> {
    rt.state
        .sync
        .sent
        .iter()
        .filter_map(|cmd| match cmd {
            Command::Call {
                call,
                kind: k,
                payload,
                ..
            } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn reply_ok(rt: &mut Runtime<State>, call: u64, payload: Value) {
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: Ok(Some(payload.clone())),
        });
        true
    });
    settle(rt);
}

fn reply_err(rt: &mut Runtime<State>, call: u64, code: &str, message: &str) {
    let code = code.to_owned();
    let message = message.to_owned();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: Err(WsError {
                code: code.clone(),
                message: message.clone(),
                details: None,
            }),
        });
        true
    });
    settle(rt);
}

#[test]
fn pairing_code_shows_qr_access_choice_countdown_and_regenerates_on_expiry() {
    let mut rt = desktop_about();
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(&mut rt, list_call, json!([]));

    // Open inline pairing panel -> sends pairing.create with default Full control.
    tap(&mut rt, "device-trust-pair-toggle");
    let (call1, payload1) =
        last_call_of(&rt, WsRequestType::PairingCreate).expect("pairing.create sent");
    assert_eq!(payload1, json!({ "access": "full-control" }));

    let now_ms = 1_700_000_000_000_u64;
    reply_ok(
        &mut rt,
        call1,
        json!({
            "url": "https://troupe.example/#pair=secret-one&host=host-1&key=fp-1",
            "expiresAt": now_ms + 120_000,
        }),
    );

    assert!(present(&rt, "device-trust-pairing-qr"));
    assert!(shows(&rt, "https://troupe.example/"));
    assert!(!shows(&rt, "secret-one"), "pairing secret never appears as visible text");
    assert!(shows(&rt, "Expires in 2:00"));
    assert!(shows(&rt, "Full control"));
    assert!(shows(&rt, "View only"));
    assert!(shows(&rt, "New code"));
    assert!(shows(
        &rt,
        "This single-use link grants full control: prompt agents, run commands, and edit files. Share it only with devices you trust."
    ));

    // Switch access choice to View only -> sends pairing.create with view-only.
    tap(&mut rt, "device-trust-access-view-only");
    let (call2, payload2) =
        last_call_of(&rt, WsRequestType::PairingCreate).expect("view-only pairing.create");
    assert_ne!(call2, call1);
    assert_eq!(payload2, json!({ "access": "view-only" }));
    reply_ok(
        &mut rt,
        call2,
        json!({
            "url": "https://troupe.example/#pair=secret-two&host=host-1&key=fp-1",
            "expiresAt": now_ms + 65_000,
        }),
    );
    assert!(shows(&rt, "Expires in 1:05"));
    assert!(shows(
        &rt,
        "This single-use link grants view-only access to live sessions on this server. Share it only with devices you trust."
    ));

    // Advance wall clock by 5s -> countdown ticks down.
    rt.update_if(|s, tx| {
        s.device_trust.now_ms_override = Some(now_ms + 5_000);
        s.device_trust_tick(5.0, tx);
        true
    });
    settle(&mut rt);
    assert!(shows(&rt, "Expires in 1:00"));

    // Advance past expiry -> auto-regenerates a fresh pairing.create call.
    let before = calls_of(&rt, WsRequestType::PairingCreate).len();
    rt.update_if(|s, tx| {
        s.device_trust.now_ms_override = Some(now_ms + 65_000);
        s.device_trust_tick(65.0, tx);
        true
    });
    settle(&mut rt);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), before + 1);
    let (call3, payload3) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload3, json!({ "access": "view-only" }));
    reply_ok(
        &mut rt,
        call3,
        json!({
            "url": "https://troupe.example/#pair=secret-three&host=host-1&key=fp-1",
            "expiresAt": now_ms + 185_000,
        }),
    );
    assert!(shows(&rt, "Expires in 2:00"));

    // Manual "New code" regenerate button also sends pairing.create.
    let before_manual = calls_of(&rt, WsRequestType::PairingCreate).len();
    tap(&mut rt, "device-trust-pairing-regenerate");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), before_manual + 1);
}

#[test]
fn administrator_off_policy_shows_exact_literal_and_blocks_pairing_and_list() {
    let mut s = loaded();
    s.first_run.remote_policy = Some("off".into());
    let mut rt = open_about_runtime(s);

    assert!(shows(&rt, "Turned off by your administrator"));
    assert!(calls_of(&rt, WsRequestType::DevicesList).is_empty());
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty());
    assert!(!present(&rt, "device-trust-pair-toggle"));

    // Even if pairing is forced open under off policy, pairing panel shows the exact literal.
    rt.update_if(|s, _| {
        s.device_trust.pairing_open = true;
        s.start_device_pairing();
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "device-trust-pairing-policy-off"));
    assert!(shows(&rt, "Turned off by your administrator"));
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty());
}

#[test]
fn approve_reject_and_revoke_send_exact_methods_and_revoke_requires_confirmation() {
    let mut rt = desktop_about();
    let now_ms = 1_700_000_000_000_u64;

    // Authenticate as dev-self so "This device" badge is rendered.
    rt.update_if(|s, _| {
        s.apply(Output::Authenticated(AuthenticatedReply {
            device: Some(AuthDevice {
                id: "dev-self".into(),
                approval: DeviceApproval::Approved,
                access: DeviceAccess::FullControl,
            }),
            ..Default::default()
        }));
        true
    });

    // Deliver live device.paired event carrying the 6-digit approval code for dev-pending.
    rt.update_if(move |s, _| {
        s.apply(Output::Event(WsEvent {
            sid: None,
            seq: 0,
            kind: WsEventType::DevicePaired,
            payload: json!({
                "device": {
                    "id": "dev-pending",
                    "name": "Alice's iPhone",
                    "platform": "iOS",
                    "firstSeen": now_ms - 10_000,
                    "lastSeen": now_ms - 5_000,
                    "access": "full-control",
                    "approval": "pending",
                    "revoked": false
                },
                "approvalCode": "482913"
            }),
        }));
        true
    });

    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(
        &mut rt,
        list_call,
        json!([
            {
                "id": "dev-pending",
                "name": "Alice's iPhone",
                "platform": "iOS",
                "firstSeen": now_ms - 10_000,
                "lastSeen": now_ms - 5_000,
                "access": "full-control",
                "approval": "pending",
                "revoked": false
            },
            {
                "id": "dev-reject-me",
                "name": "Unknown Tablet",
                "platform": "Android",
                "firstSeen": now_ms - 20_000,
                "lastSeen": now_ms - 15_000,
                "access": "view-only",
                "approval": "pending",
                "revoked": false
            },
            {
                "id": "dev-self",
                "name": "Work MacBook",
                "platform": "macOS",
                "firstSeen": now_ms - 300_000,
                "lastSeen": now_ms - 120_000,
                "access": "full-control",
                "approval": "approved",
                "revoked": false
            },
            {
                "id": "dev-other",
                "name": "Desk Linux",
                "platform": "Linux",
                "firstSeen": now_ms - 600_000,
                "lastSeen": now_ms - 180_000,
                "access": "view-only",
                "approval": "approved",
                "revoked": false
            }
        ]),
    );

    // Verify rendered metadata, badges, and short code.
    assert!(shows(&rt, "Alice's iPhone"));
    assert!(shows(&rt, "482913"));
    assert!(shows(&rt, "Pending approval"));
    assert!(shows(&rt, "Work MacBook"));
    assert!(shows(&rt, "This device"));
    assert!(shows(&rt, "Approved"));
    assert!(shows(&rt, "macOS · Full control · Last seen 2m ago"));
    assert!(shows(&rt, "Linux · View only · Last seen 3m ago"));

    // Approve sends devices.approve with exact deviceId, approvalCode, and access.
    tap(&mut rt, "device-approve-dev-pending");
    let (approve_call, approve_payload) =
        last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(
        approve_payload,
        json!({
            "deviceId": "dev-pending",
            "approvalCode": "482913",
            "access": "full-control",
        })
    );
    reply_ok(
        &mut rt,
        approve_call,
        json!({
            "id": "dev-pending",
            "name": "Alice's iPhone",
            "platform": "iOS",
            "firstSeen": now_ms - 10_000,
            "lastSeen": now_ms - 5_000,
            "access": "full-control",
            "approval": "approved",
            "revoked": false
        }),
    );

    // Reject sends devices.reject with exact deviceId.
    tap(&mut rt, "device-reject-dev-reject-me");
    let (reject_call, reject_payload) =
        last_call_of(&rt, WsRequestType::DevicesReject).expect("devices.reject sent");
    assert_eq!(reject_payload, json!({ "deviceId": "dev-reject-me" }));
    reply_ok(
        &mut rt,
        reject_call,
        json!({ "deviceId": "dev-reject-me", "rejected": true }),
    );

    // Clicking Revoke on an approved row opens ConfirmDialog and does NOT send devices.revoke yet.
    assert!(calls_of(&rt, WsRequestType::DevicesRevoke).is_empty());
    tap(&mut rt, "device-revoke-dev-other");
    assert!(rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(shows(&rt, "Revoke device?"));
    assert!(shows(
        &rt,
        "Desk Linux will be disconnected and must pair again to reconnect."
    ));
    assert!(
        calls_of(&rt, WsRequestType::DevicesRevoke).is_empty(),
        "revoke must not send before confirmation"
    );

    // Cancelling the dialog keeps devices.revoke unsent.
    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(calls_of(&rt, WsRequestType::DevicesRevoke).is_empty());

    // Confirming sends devices.revoke with exact deviceId.
    tap(&mut rt, "device-revoke-dev-other");
    tap(&mut rt, "confirm");
    let (revoke_call, revoke_payload) =
        last_call_of(&rt, WsRequestType::DevicesRevoke).expect("devices.revoke sent");
    assert_eq!(revoke_payload, json!({ "deviceId": "dev-other" }));
    reply_ok(
        &mut rt,
        revoke_call,
        json!({ "deviceId": "dev-other", "revoked": true }),
    );
    assert!(!rt.state.overlays.is_open(REVOKE_CONFIRM));

    // Self-revoke shows explicit self-disconnect warning copy.
    tap(&mut rt, "device-revoke-dev-self");
    assert!(shows(&rt, "Revoke this device?"));
    assert!(shows(
        &rt,
        "Warning: Work MacBook is this device. Revoking it will disconnect your session immediately and require pairing again from another trusted device."
    ));
}

#[test]
fn empty_loading_and_error_states_render_exact_copy() {
    let mut rt = desktop_about();
    assert!(present(&rt, "device-trust-loading"));
    assert!(shows(&rt, "Loading paired devices"));

    // Empty list literal.
    let (call1, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(&mut rt, call1, json!([]));
    assert!(present(&rt, "device-trust-empty"));
    assert!(shows(&rt, "No paired devices"));
    assert!(shows(&rt, "Devices that scan a pairing QR code appear here."));

    // Error state literal + Try again button.
    tap(&mut rt, "device-trust-refresh");
    let (call2, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_err(&mut rt, call2, "INTERNAL", "boom");
    assert!(present(&rt, "device-trust-error"));
    assert!(shows(&rt, "Could not load paired devices."));
    assert!(present(&rt, "device-trust-retry"));
    let before_retry = calls_of(&rt, WsRequestType::DevicesList).len();
    tap(&mut rt, "device-trust-retry");
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), before_retry + 1);
}

#[test]
fn pending_approval_screen_shows_literal_code_and_cancel_forgets_credential() {
    let mut s = loaded();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    s.apply(Output::DeviceWaiting {
        approval_code: Some("904217".into()),
    });
    let mut rt = runtime_with(s, (1280.0, 800.0));

    assert!(present(&rt, "device-pending-screen"));
    assert!(!present(&rt, "shell-rail"), "full-screen gate replaces shell");
    assert!(shows(&rt, "Waiting for approval"));
    assert!(shows(
        &rt,
        "Confirm this code matches on a trusted device, then approve access."
    ));
    assert!(shows(&rt, "Approval code"));
    assert!(shows(&rt, "904217"));
    assert!(shows(&rt, "Cancel"));

    tap(&mut rt, "device-pending-cancel");
    assert!(
        rt.state
            .sync
            .sent
            .iter()
            .any(|cmd| matches!(cmd, Command::CancelPendingDevice)),
        "Cancel dispatches Command::CancelPendingDevice to forget pending trust"
    );
    assert!(!present(&rt, "device-pending-screen"));
    assert_eq!(rt.state.first_run.auth, AuthGate::Unauthorized);
}

#[test]
fn rejected_screen_shows_literal_and_pair_again_exits_rejected_state() {
    let mut s = loaded();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    s.apply(Output::Status(Status::Halted {
        code: "DEVICE_REJECTED".into(),
        message: "rejected".into(),
    }));
    let mut rt = runtime_with(s, (1280.0, 800.0));

    assert!(present(&rt, "device-rejected-screen"));
    assert!(!present(&rt, "shell-rail"), "full-screen gate replaces shell");
    assert!(shows(&rt, "This device was not approved"));
    assert!(shows(
        &rt,
        "This pairing request was rejected. Ask a trusted device for a new pairing code to try again."
    ));
    assert!(shows(&rt, "Pair again"));

    tap(&mut rt, "device-rejected-pair-again");
    assert!(
        rt.state
            .sync
            .sent
            .iter()
            .any(|cmd| matches!(cmd, Command::CancelPendingDevice))
    );
    assert!(!present(&rt, "device-rejected-screen"));
    assert_eq!(rt.state.first_run.auth, AuthGate::Unauthorized);
}

#[test]
fn secure_context_required_shows_clear_message_instead_of_pairing() {
    let mut s = loaded();
    s.first_run.gate = Gate::Ok;
    s.first_run.writes = Writes::Admitted;
    s.first_run.remote_policy = Some("unrestricted".into());
    s.device_security = DeviceSecurityState::SecureContextRequired;
    let mut rt = open_about_runtime(s);

    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(&mut rt, list_call, json!([]));

    tap(&mut rt, "device-trust-pair-toggle");
    assert!(present(&rt, "device-trust-secure-context"));
    assert!(shows(&rt, "Secure connection required for device pairing"));
    assert!(shows(
        &rt,
        "Open Troupe over HTTPS or localhost to create a device key and pair this browser. Plain HTTP LAN pages cannot use WebCrypto device keys."
    ));
    assert!(!present(&rt, "device-trust-pairing-qr"));
    assert!(
        calls_of(&rt, WsRequestType::PairingCreate).is_empty(),
        "SecureContextRequired must not call pairing.create"
    );
}

#[test]
fn manual_six_digit_code_enables_approve_when_no_live_event_was_received() {
    let mut rt = desktop_about();
    let now_ms = 1_700_000_000_000_u64;
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(
        &mut rt,
        list_call,
        json!([
            {
                "id": "dev-manual",
                "name": "Browser Tab",
                "platform": "web",
                "firstSeen": now_ms - 5_000,
                "lastSeen": now_ms - 1_000,
                "access": "view-only",
                "approval": "pending",
                "revoked": false
            }
        ]),
    );

    assert!(present(&rt, "device-manual-code-dev-manual"));
    // Attempting approve with fewer than 6 digits sends nothing.
    rt.update_if(|s, _| {
        s.device_trust
            .manual_codes
            .insert("dev-manual".into(), rune::TextEdit::new("123"));
        s.approve_device("dev-manual", DeviceAccess::ViewOnly);
        true
    });
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty());

    // Entering a 6-digit code enables approval and sends devices.approve.
    rt.update_if(|s, _| {
        s.device_trust
            .manual_codes
            .insert("dev-manual".into(), rune::TextEdit::new("731904"));
        true
    });
    settle(&mut rt);
    tap(&mut rt, "device-approve-dev-manual");
    let (_, payload) =
        last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(
        payload,
        json!({
            "deviceId": "dev-manual",
            "approvalCode": "731904",
            "access": "view-only",
        })
    );
}

#[test]
fn switching_pairing_access_clears_old_qr_and_blocks_copying_stale_link() {
    let mut rt = desktop_about();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(&mut rt, list_call, json!([]));

    tap(&mut rt, "device-trust-pair-toggle");
    let (call1, _) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    let now_ms = 1_700_000_000_000_u64;
    reply_ok(
        &mut rt,
        call1,
        json!({
            "url": "https://troupe.example/#pair=full-control-secret&host=host-1&key=fp-1",
            "expiresAt": now_ms + 120_000,
        }),
    );
    assert!(present(&rt, "device-trust-pairing-qr"));
    assert!(present(&rt, "device-trust-pairing-copy"));

    // Downgrade from Full control -> View only: old QR and Copy link must vanish immediately.
    tap(&mut rt, "device-trust-access-view-only");
    let (call2, payload2) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_ne!(call2, call1);
    assert_eq!(payload2, json!({ "access": "view-only" }));
    assert!(!present(&rt, "device-trust-pairing-qr"), "stale full-control QR must not stay visible");
    assert!(!present(&rt, "device-trust-pairing-copy"), "stale full-control copy button must not stay enabled");
    assert!(present(&rt, "device-trust-pairing-loading"));
    assert!(rt.state.device_trust.qr.is_none());
    assert!(rt.state.device_trust.pairing.url.is_none());

    // Attempting to copy while the View-only code is in flight must never copy the stale link.
    rt.update_if(|s, tx| {
        s.copy_pairing_link();
        s.device_trust_tick(1.0, tx);
        true
    });
    assert!(clipboard.text().is_none(), "stale full-control URL must never be copied");

    // Once View-only reply lands, QR and Copy link appear for the new view-only URL.
    reply_ok(
        &mut rt,
        call2,
        json!({
            "url": "https://troupe.example/#pair=view-only-secret&host=host-1&key=fp-1",
            "expiresAt": now_ms + 120_000,
        }),
    );
    assert!(present(&rt, "device-trust-pairing-qr"));
    tap(&mut rt, "device-trust-pairing-copy");
    rt.update_if(|s, tx| {
        s.device_trust_tick(2.0, tx);
        true
    });
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("https://troupe.example/#pair=view-only-secret&host=host-1&key=fp-1")
    );
}

#[test]
fn failed_revoke_keeps_confirm_dialog_open_and_shows_visible_error_copy() {
    let mut rt = desktop_about();
    let now_ms = 1_700_000_000_000_u64;
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(
        &mut rt,
        list_call,
        json!([
            {
                "id": "dev-other",
                "name": "Desk Linux",
                "platform": "Linux",
                "firstSeen": now_ms - 600_000,
                "lastSeen": now_ms - 180_000,
                "access": "view-only",
                "approval": "approved",
                "revoked": false
            }
        ]),
    );

    tap(&mut rt, "device-revoke-dev-other");
    assert!(rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(!present(&rt, "device-revoke-dialog-error"));

    // Forbidden error keeps dialog open and renders exact React/Rune error copy inside the modal.
    tap(&mut rt, "confirm");
    let (revoke_call1, _) = last_call_of(&rt, WsRequestType::DevicesRevoke).unwrap();
    reply_err(&mut rt, revoke_call1, "DEVICE_MANAGEMENT_FORBIDDEN", "nope");
    assert!(rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(present(&rt, "device-revoke-dialog-error"));
    assert!(shows(&rt, "This device isn't allowed to manage paired devices."));

    // Generic error updates the visible error inside the open confirm dialog.
    tap(&mut rt, "confirm");
    let (revoke_call2, _) = last_call_of(&rt, WsRequestType::DevicesRevoke).unwrap();
    assert_ne!(revoke_call2, revoke_call1);
    reply_err(&mut rt, revoke_call2, "INTERNAL", "boom");
    assert!(rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(present(&rt, "device-revoke-dialog-error"));
    assert!(shows(&rt, "Could not update device trust. Try again."));

    // A successful retry closes the dialog.
    tap(&mut rt, "confirm");
    let (revoke_call3, _) = last_call_of(&rt, WsRequestType::DevicesRevoke).unwrap();
    reply_ok(&mut rt, revoke_call3, json!({ "deviceId": "dev-other", "revoked": true }));
    assert!(!rt.state.overlays.is_open(REVOKE_CONFIRM));
}
