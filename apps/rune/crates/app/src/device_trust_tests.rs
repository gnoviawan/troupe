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

pub(crate) fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.016);
    }
}

/// Runs the app's own per-frame poll at frame time `now` (seconds), as the desktop and web
/// loops do; the view rebuilds only when it reports a change.
fn poll(rt: &mut Runtime<State>, now: f64) -> bool {
    rt.update_if(|s, tx| crate::poll(s, now, tx))
}

/// Device trust's own tick at `now`, without forcing a rebuild: `(changed, next_wake)`.
fn device_tick(rt: &mut Runtime<State>, now: f64) -> (bool, Option<f64>) {
    let mut out = (false, None);
    rt.update_if(|s, tx| {
        out = s.device_trust_tick(now, tx);
        false
    });
    out
}

pub(crate) fn shows(rt: &Runtime<State>, literal: &str) -> bool {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .any(|t| t.contains(literal))
}

/// Settings on Remote access, where the devices, pairing and the tunnel live since #2840.
fn open_about_runtime(state: State) -> Runtime<State> {
    let mut rt = runtime_with(state, (1280.0, 2600.0));
    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_remote_access::PAGE));
        true
    });
    settle(&mut rt);
    rt
}

/// Remote access's Add a device sheet on Pair without GitHub (the only pairing panel since
/// #2840), or the sheet closed when that panel is showing (the old Pair a device toggle).
fn pair_toggle(rt: &mut Runtime<State>) {
    use crate::settings_remote_access::AddChoice;
    rt.update_if(|s, _| {
        if s.remote_access.sheet_open && s.remote_access.choice == Some(AddChoice::Pair) {
            s.remote_access_close_sheet();
        } else {
            s.remote_access_open_sheet();
            s.remote_access_choose(AddChoice::Pair);
        }
        true
    });
    settle(rt);
}

/// Settings reopened on Remote access with Pair without GitHub showing.
fn reopen_pairing(s: &mut State) {
    s.open_settings(Some(crate::settings_remote_access::PAGE));
    s.remote_access_open_sheet();
    s.remote_access_choose(crate::settings_remote_access::AddChoice::Pair);
}

/// An approved device's `…` menu, then Remove (the old Revoke button).
fn remove(rt: &mut Runtime<State>, id: &str) {
    tap(rt, &format!("remote-access-device-more-{id}"));
    tap(rt, &format!("remote-access-device-menu-{id}-item0"));
}

/// The desktop host's own config: it carries the host-local credential the tunnel poll reads
/// the host's remote-writes setting with.
pub(crate) fn host_config() -> client::Config {
    client::Config {
        base_url: "http://127.0.0.1:1".into(),
        token: None,
        device_id: "d".into(),
        client_instance_id: "i".into(),
        seed: 0,
        expected_host_id: None,
        host_local: Some(client::HostLocalCredential::new(|| Some("host-proof".into()))),
        device: None,
    }
}

pub(crate) fn desktop_about() -> Runtime<State> {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(host_config());
    s.about.host_allows_writes = true;
    // A running web address gives Pair without GitHub its route; the host lets devices make
    // changes ("Let my devices make changes" on).
    s.about.tunnel.running = true;
    s.about.tunnel.host_writes_read = true;
    s.troupe_connect.notice_host_writes = Some(true);
    open_about_runtime(s)
}

pub(crate) fn last_call_of(rt: &Runtime<State>, kind: WsRequestType) -> Option<(u64, Value)> {
    rt.state.session.sync.sent.iter().rev().find_map(|cmd| match cmd {
        Command::Call {
            call,
            kind: k,
            payload,
            ..
        } if *k == kind => Some((*call, payload.clone())),
        _ => None,
    })
}

pub(crate) fn calls_of(rt: &Runtime<State>, kind: WsRequestType) -> Vec<(u64, Value)> {
    rt.state
        .session.sync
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

pub(crate) fn reply_ok(rt: &mut Runtime<State>, call: u64, payload: Value) {
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: Ok(Some(payload.clone())),
        });
        true
    });
    settle(rt);
}

pub(crate) fn reply_err(rt: &mut Runtime<State>, call: u64, code: &str, message: &str) {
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

/// #2840: under End-to-end encrypted only the host has no pairing route, so Pair without
/// GitHub is disabled with the reason and a Change link to the switch, instead of failing.
#[test]
fn pair_without_github_is_disabled_under_relay_only_with_a_change_link() {
    let mut rt = desktop_about();
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(&mut rt, list_call, json!([]));
    rt.update_if(|s, _| {
        s.about.tunnel.relay_only = true;
        s.about.tunnel.running = false;
        true
    });
    settle(&mut rt);

    pair_toggle(&mut rt);
    assert!(present(&rt, "remote-access-pair-blocked-conflict"));
    assert!(shows(&rt, "Needs Troupe Connect online: End-to-end encrypted only pairs through it. Devices signed in with GitHub don't need this."));
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty(), "no pairing.create under relay-only");
    assert!(!rt.state.device_trust.pairing_open);
    // Change closes the sheet and rings End-to-end encrypted only.
    tap(&mut rt, "remote-access-pair-blocked-change");
    assert!(!rt.state.remote_access.sheet_open);
    assert!(rt.state.remote_access_pulsing(model::remote_access::anchor::E2EE_ONLY));

    // Without End-to-end encrypted only, no running address points at Web address instead.
    rt.update_if(|s, _| {
        s.about.tunnel.relay_only = false;
        true
    });
    pair_toggle(&mut rt);
    assert!(shows(&rt, "Turn on a web address first."));
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty());
    // H3 (#2844): a linked host with its relay up pairs through Troupe Connect, even under
    // End-to-end encrypted only and with no web address (React `relayPairing`).
    pair_toggle(&mut rt);
    rt.update_if(|s, _| {
        s.about.tunnel.relay_only = true;
        let mut status = crate::settings_troupe_connect_tests::sample_host_status("https://connect.usetroupe.dev");
        status.linked = true;
        status.relay_connected = true;
        status.e2ee_only = true;
        s.troupe_connect.model.host_status = Some(status);
        true
    });
    settle(&mut rt);
    assert!(rt.state.remote_access_pair_blocked().is_none());
}

#[test]
fn pairing_code_shows_qr_access_choice_countdown_and_regenerates_on_expiry() {
    let mut rt = desktop_about();
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(&mut rt, list_call, json!([]));

    // Open inline pairing panel -> sends pairing.create with default Full control.
    pair_toggle(&mut rt);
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

    // A quiet About page repaints the countdown each second: the app's own poll reports the
    // turnover as a frame change, and nothing else forces the view to rebuild. A first poll
    // inside the same second settles the app's own start-up work and shows no turnover.
    poll(&mut rt, 0.5);
    settle(&mut rt);
    assert!(shows(&rt, "Expires in 2:00"));
    assert!(poll(&mut rt, 1.0), "the countdown's turnover marks the frame changed");
    settle(&mut rt);
    assert!(shows(&rt, "Expires in 1:59"), "the countdown repainted on its own");
    assert!(!shows(&rt, "Expires in 2:00"));
    let (changed, wake) = device_tick(&mut rt, 1.5);
    assert!(!changed, "no turnover within the same second: no repaint");
    assert_eq!(wake, Some(2.0), "the next wake lands on the next turnover");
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

    // Five seconds on the frame clock (the reply arrived at 1.0) -> countdown ticks down.
    assert!(poll(&mut rt, 6.0), "the countdown's turnover marks the frame changed");
    settle(&mut rt);
    assert!(shows(&rt, "Expires in 1:00"));

    // Advance past expiry -> auto-regenerates a fresh pairing.create call.
    let before = calls_of(&rt, WsRequestType::PairingCreate).len();
    assert!(poll(&mut rt, 66.0), "an expired code's regeneration marks the frame changed");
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

    assert!(shows(&rt, "Your administrator turned off remote access."));
    assert!(calls_of(&rt, WsRequestType::DevicesList).is_empty());
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty());
    assert!(!present(&rt, "device-trust-pair-toggle"));

    // Even if pairing is forced open under off policy, no pairing panel renders (React mounts
    // none either) and the admin-off literal stays.
    rt.update_if(|s, _| {
        s.device_trust.pairing_open = true;
        s.start_device_pairing();
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, "device-trust-pairing-body"));
    assert!(present(&rt, "device-trust-policy-off"));
    assert!(shows(&rt, "Your administrator turned off remote access."));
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

    // Verify rendered metadata, badges, and short code (build contract 2026-12-18 request line).
    assert!(shows(&rt, "Alice's iPhone wants to join. It should show"));
    assert!(shows(&rt, "482 913"));
    assert!(shows(&rt, "Work MacBook"));
    assert!(shows(&rt, "This device"));
    assert!(shows(&rt, "macOS · Paired with a code · Last seen 2m ago"));
    assert!(shows(&rt, "Linux · Paired with a code · Last seen 3m ago"));

    // Allow, full control approves with the exact deviceId and approvalCode as view only,
    // then raises the device to full control (`allowDevice`).
    tap(&mut rt, "device-allow-full-dev-pending");
    let (approve_call, approve_payload) =
        last_call_of(&rt, WsRequestType::DevicesApprove).expect("devices.approve sent");
    assert_eq!(
        approve_payload,
        json!({
            "deviceId": "dev-pending",
            "approvalCode": "482913",
            "access": "view-only",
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
            "access": "view-only",
            "approval": "approved",
            "revoked": false
        }),
    );
    let (_, raise) = last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access sent");
    assert_eq!(raise, json!({ "deviceId": "dev-pending", "access": "full-control" }));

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

    // Remove in an approved row's menu opens ConfirmDialog and does NOT send devices.revoke yet.
    assert!(calls_of(&rt, WsRequestType::DevicesRevoke).is_empty());
    remove(&mut rt, "dev-other");
    assert!(rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(shows(&rt, "Remove Desk Linux?"));
    assert!(shows(&rt, "It will need to sign in or pair again."));
    assert!(
        calls_of(&rt, WsRequestType::DevicesRevoke).is_empty(),
        "revoke must not send before confirmation"
    );

    // Cancelling the dialog keeps devices.revoke unsent.
    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(calls_of(&rt, WsRequestType::DevicesRevoke).is_empty());

    // Confirming sends devices.revoke with exact deviceId.
    remove(&mut rt, "dev-other");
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

    // Removing this device asks the same way.
    remove(&mut rt, "dev-self");
    assert!(rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(shows(&rt, "Remove Work MacBook?"));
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
    assert!(shows(&rt, "No devices yet"));
    assert!(shows(&rt, "Sign in with GitHub on your phone at app.usetroupe.dev. It shows up here."));
    assert!(!present(&rt, "device-trust-refresh"), "no Refresh button: the page refreshes itself (D13)");

    // Error state literal + Try again button.
    rt.update_if(|s, _| {
        s.refresh_devices();
        true
    });
    settle(&mut rt);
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
            .session.sync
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
            .session.sync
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
    s.apply(Output::Authenticated(AuthenticatedReply {
        device: Some(AuthDevice {
            id: "dev-self".into(),
            approval: DeviceApproval::Approved,
            access: DeviceAccess::FullControl,
        }),
        ..Default::default()
    }));
    let mut rt = open_about_runtime(s);

    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(&mut rt, list_call, json!([]));

    pair_toggle(&mut rt);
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
    tap(&mut rt, "device-allow-view-dev-manual");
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

    pair_toggle(&mut rt);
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
        s.copy_pairing_link(tx);
        true
    });
    settle(&mut rt);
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

    remove(&mut rt, "dev-other");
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

#[test]
fn unresolved_remote_policy_fails_closed_until_health_resolves() {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    // Unresolved (None) on desktop before /health resolves.
    s.first_run.remote_policy = None;
    let mut rt = open_about_runtime(s);

    assert!(present(&rt, "device-trust-policy-unresolved"));
    assert!(shows(&rt, "Checking remote access status…"));
    assert!(!present(&rt, "device-trust-pair-toggle"));
    assert!(!present(&rt, "device-trust-refresh"));
    assert!(!present(&rt, "device-trust-pairing-qr"));
    assert!(calls_of(&rt, WsRequestType::DevicesList).is_empty());
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty());

    // Even programmatic pairing/list/approve/reject/revoke calls must fail closed while unresolved.
    let sample = troupe_protocol::ws::DevicePublic {
        id: "dev-1".into(),
        name: "Phone".into(),
        platform: "iOS".into(),
        first_seen: 1_000,
        last_seen: 2_000,
        access: DeviceAccess::FullControl,
        approval: DeviceApproval::Approved,
        revoked: false,
        origin: troupe_protocol::ws::DeviceOrigin::Paired,
        compat: false,
        requires_token_rotation: false,
        can_approve: false,
        changes_requested: false,
    };
    rt.update_if(move |s, _| {
        s.device_trust.list.pending_approval_codes.insert("dev-p".into(), "123456".into());
        s.remote_access_open_sheet();
        s.remote_access_choose(crate::settings_remote_access::AddChoice::Pair);
        s.start_device_pairing();
        s.refresh_devices();
        s.approve_device("dev-p", DeviceAccess::FullControl);
        s.reject_device("dev-p");
        s.request_revoke_device(sample.clone());
        s.confirm_revoke_device();
        true
    });
    settle(&mut rt);
    assert!(calls_of(&rt, WsRequestType::DevicesList).is_empty());
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty());
    assert!(calls_of(&rt, WsRequestType::DevicesApprove).is_empty());
    assert!(calls_of(&rt, WsRequestType::DevicesReject).is_empty());
    assert!(calls_of(&rt, WsRequestType::DevicesRevoke).is_empty());
    assert!(!rt.state.overlays.is_open(REVOKE_CONFIRM));

    // Explicit "unresolved" string also stays closed.
    rt.update_if(|s, _| {
        s.first_run.remote_policy = Some("unresolved".into());
        s.device_trust_reconcile();
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "device-trust-policy-unresolved"));
    assert!(calls_of(&rt, WsRequestType::DevicesList).is_empty());

    // Once /health resolves to unrestricted, Paired devices loads and unlocks Pair a device.
    rt.update_if(|s, _| {
        s.about_fetched(
            crate::settings_server::AboutFetch::TunnelHealth,
            Ok(json!({ "status": "ok", "remotePolicy": "unrestricted" })),
        );
        true
    });
    settle(&mut rt);
    assert!(!present(&rt, "device-trust-policy-unresolved"));
    assert!(present(&rt, "remote-access-devices-card"));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), 1);

    // If policy instead resolves to "off", it locks down to the admin-off notice.
    let mut s_off = loaded();
    s_off.first_run.remote_policy = None;
    let mut rt_off = open_about_runtime(s_off);
    assert!(present(&rt_off, "device-trust-policy-unresolved"));
    rt_off.update_if(|s, _| {
        s.about_fetched(
            crate::settings_server::AboutFetch::TunnelHealth,
            Ok(json!({ "status": "ok", "remotePolicy": "off" })),
        );
        true
    });
    settle(&mut rt_off);
    assert!(present(&rt_off, "device-trust-policy-off"));
    assert!(shows(&rt_off, "Your administrator turned off remote access."));
    assert!(calls_of(&rt_off, WsRequestType::DevicesList).is_empty());
}

#[test]
fn tokenless_device_auth_unavailable_shows_recovery_screen_and_reaches_token_gate() {
    let mut s = loaded();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    let mut rt = runtime_with(s, (1280.0, 800.0));

    rt.update_if(|s, _| {
        s.apply(Output::Status(Status::Halted {
            code: "DEVICE_AUTH_UNAVAILABLE".into(),
            message: "the device credential could not sign this challenge".into(),
        }));
        true
    });
    settle(&mut rt);

    assert!(present(&rt, "device-auth-unavailable-screen"));
    assert!(shows(&rt, "Device sign-in unavailable"));
    assert!(present(&rt, "device-recovery-enter-token"));

    tap(&mut rt, "device-recovery-enter-token");
    assert!(!present(&rt, "device-auth-unavailable-screen"));
    assert!(present(&rt, "token-gate"));
    assert!(shows(&rt, "Server access token required"));
    assert!(
        !rt.state
            .session.sync
            .sent
            .iter()
            .any(|c| matches!(c, Command::CancelPendingDevice)),
        "auth-unavailable recovery must not clear credentials for other hosts"
    );
}

/// #2983 review: on web the first-run gate is Ok after boot, so a revoked halt brings the token
/// screen up in place of the offline screen. It says why, and a computer on the signed-in
/// Connect account offers Pair again with a fresh grant.
#[test]
fn a_revoked_key_on_web_says_why_on_the_token_screen_and_offers_pair_again_for_a_fleet_host() {
    let mut s = loaded();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    s.first_run.health_host_id = Some("host-web".into());
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.apply(Output::Status(Status::Halted { code: "AUTH_REVOKED".into(), message: "revoked".into() }));
        true
    });
    settle(&mut rt);

    assert_eq!(rt.state.first_run.auth, AuthGate::Unauthorized);
    assert!(present(&rt, "token-gate"));
    assert!(shows(&rt, "This computer no longer accepts this device's key. Pair again to connect with a new one."));
    assert!(!present(&rt, "token-pair-again"), "not on a Connect account: the pairing link or token is the way back");

    rt.update_if(|s, _| {
        s.troupe_connect.model.session = Some(crate::settings_troupe_connect_tests::sample_session());
        s.troupe_connect.model.fleet_hosts = vec![serde_json::from_value(json!({
            "hostId": "host-web", "displayName": "Studio Mac", "publicSpki": "k"
        }))
        .unwrap()];
        true
    });
    settle(&mut rt);
    assert!(shows(&rt, "Studio Mac no longer accepts this device's key. Pair again to connect with a new one."));
    assert!(present(&rt, "token-pair-again"));
}

#[test]
fn a_token_refusal_on_web_shows_no_refused_key_line() {
    let mut s = loaded();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.apply(Output::Status(Status::Halted { code: "UNAUTHORIZED".into(), message: "no".into() }));
        true
    });
    settle(&mut rt);
    assert!(present(&rt, "token-gate"));
    assert!(!present(&rt, "token-refused-key"));
}

#[test]
fn tokenless_host_key_changed_shows_recovery_screen_and_clears_only_that_host_for_token_gate() {
    let mut s = loaded();
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    let mut rt = runtime_with(s, (1280.0, 800.0));

    rt.update_if(|s, _| {
        s.apply(Output::Status(Status::Halted {
            code: "HOST_KEY_CHANGED".into(),
            message: "the host key changed; pair this device again".into(),
        }));
        true
    });
    settle(&mut rt);

    assert!(present(&rt, "device-host-key-changed-screen"));
    assert!(shows(&rt, "Host key changed"));
    assert!(present(&rt, "device-recovery-enter-token"));

    tap(&mut rt, "device-recovery-enter-token");
    assert!(!present(&rt, "device-host-key-changed-screen"));
    assert!(present(&rt, "token-gate"));
    assert!(shows(&rt, "Server access token required"));
    assert!(
        rt.state
            .session.sync
            .sent
            .iter()
            .any(|c| matches!(c, Command::CancelPendingDevice)),
        "host-key-changed recovery clears only that host's pinned trust"
    );
}

#[test]
fn terminal_non_rejection_halt_clears_stale_waiting_gate_to_reveal_recovery() {
    for code in ["DEVICE_REVOKED", "AUTH_UNKNOWN_CREDENTIAL", "PAIRING_EXPIRED"] {
        let mut s = loaded();
        s.first_run.gate = Gate::Ok;
        s.first_run.auth = AuthGate::Ok;
        let mut rt = runtime_with(s, (1280.0, 800.0));

        rt.update_if(|s, _| {
            s.apply(Output::DeviceWaiting {
                approval_code: Some("904217".into()),
            });
            true
        });
        settle(&mut rt);
        assert!(present(&rt, "device-pending-screen"), "waiting gate visible before halt ({code})");

        rt.update_if(move |s, _| {
            s.apply(Output::Status(Status::Halted {
                code: code.into(),
                message: "terminal failure".into(),
            }));
            true
        });
        settle(&mut rt);

        assert!(
            !present(&rt, "device-pending-screen"),
            "stale waiting gate must clear on terminal halt ({code})"
        );
        assert!(
            present(&rt, "token-gate"),
            "token/re-pair recovery screen must be revealed after terminal halt ({code})"
        );
    }
}

fn web_about(standalone: bool, access: DeviceAccess) -> Runtime<State> {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    s.first_run.writes = Writes::Admitted;
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.standalone_server = standalone;
    s.apply(Output::Authenticated(AuthenticatedReply {
        device: Some(AuthDevice {
            id: "dev-self".into(),
            approval: DeviceApproval::Approved,
            access,
        }),
        ..Default::default()
    }));
    open_about_runtime(s)
}

#[test]
fn a_shared_live_web_client_pairs_only_as_a_full_control_device() {
    // A standalone server's client waits for `/server/config`, as Connect another device did.
    let mut standalone = web_about(true, DeviceAccess::FullControl);
    pair_toggle(&mut standalone);
    assert!(calls_of(&standalone, WsRequestType::PairingCreate).is_empty());

    let mut view_only = web_about(false, DeviceAccess::ViewOnly);
    pair_toggle(&mut view_only);
    assert!(shows(&view_only, "This device isn't allowed to pair new devices."));
    assert!(calls_of(&view_only, WsRequestType::PairingCreate).is_empty());

    let mut shared = web_about(false, DeviceAccess::FullControl);
    assert!(present(&shared, "remote-access-devices-card"));
    pair_toggle(&mut shared);
    assert_eq!(calls_of(&shared, WsRequestType::PairingCreate).len(), 1);
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("no element {key}"))
}

#[test]
fn list_error_puts_try_again_inside_the_alert_at_its_right() {
    let mut rt = desktop_about();
    let (call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_err(&mut rt, call, "INTERNAL", "boom");
    let alert = rect_of(&rt, "device-trust-error-notice");
    let retry = rect_of(&rt, "device-trust-retry");
    assert!(
        retry[1] >= alert[1] && retry[1] + retry[3] <= alert[1] + alert[3],
        "{retry:?} in {alert:?}"
    );
    assert!(retry[0] > alert[0] + alert[2] / 2.0, "{retry:?} right half of {alert:?}");
}

fn health(rt: &mut Runtime<State>, body: Value) {
    rt.update_if(move |s, _| {
        s.about_fetched(crate::settings_server::AboutFetch::TunnelHealth, Ok(body));
        true
    });
    settle(rt);
}

fn host_remote_writes(rt: &mut Runtime<State>, allow: bool) {
    rt.update_if(move |s, _| {
        s.about_fetched(crate::settings_server::AboutFetch::TunnelShare, Ok(json!({ "tunnelRunning": false, "remoteWrites": allow })));
        true
    });
    settle(rt);
}

#[test]
fn desktop_full_control_follows_the_host_remote_writes_setting_not_loopback_admission() {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.about.tunnel.running = true;
    let mut rt = open_about_runtime(s);
    assert!(!rt.state.about.host_allows_writes, "fails closed until the host setting is known");

    // Loopback: /health admits this peer's writes, but the host's remote-writes setting is off.
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "unrestricted", "allowRemoteWrites": true }));
    host_remote_writes(&mut rt, false);
    assert!(!rt.state.about.host_allows_writes);
    pair_toggle(&mut rt);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).expect("pairing.create sent");
    assert_eq!(payload, json!({ "access": "view-only" }));
    let before = calls_of(&rt, WsRequestType::PairingCreate).len();
    tap(&mut rt, "device-trust-access-full-control");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), before, "Full control is not offered");

    // A later /health that still admits loopback writes does not unlock Full control.
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "unrestricted", "allowRemoteWrites": true }));
    tap(&mut rt, "device-trust-access-full-control");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), before, "still View only");

    // The host turns remote writes on: Full control becomes a choice.
    host_remote_writes(&mut rt, true);
    tap(&mut rt, "device-trust-access-full-control");
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "full-control" }));

    // Remote writes turned off again: the Full control code is replaced with View only.
    host_remote_writes(&mut rt, false);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
}

#[test]
fn desktop_full_control_fails_closed_when_the_host_setting_read_fails() {
    let mut rt = desktop_about();
    rt.update_if(|s, _| {
        s.about_fetched(
            crate::settings_server::AboutFetch::TunnelShare,
            Err(client::http::HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "forbidden".into() }),
        );
        true
    });
    settle(&mut rt);
    assert!(!rt.state.about.host_allows_writes);
}

fn standalone_server_config(allow_remote_writes: bool) -> Value {
    json!({
        "config": {
            "host": "0.0.0.0",
            "port": 8195,
            "sessionsDir": "/srv/sessions",
            "projectsFile": "/srv/projects.json",
            "allowRemoteWrites": allow_remote_writes,
            "updateChannel": "nightly",
            "updateIntervalSecs": 21600
        },
        "lanHost": "192.168.1.4"
    })
}

fn standalone_web_about(allow_remote_writes: bool) -> Runtime<State> {
    let mut rt = open_about_runtime(standalone_web_state());
    pair_toggle(&mut rt);
    server_config(&mut rt, allow_remote_writes);
    rt
}

fn server_config(rt: &mut Runtime<State>, allow_remote_writes: bool) {
    rt.update_if(move |s, _| {
        s.about_fetched(
            crate::settings_server::AboutFetch::ServerConfig,
            Ok(standalone_server_config(allow_remote_writes)),
        );
        true
    });
    settle(rt);
}

fn standalone_web_state() -> State {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    s.first_run.writes = Writes::Admitted;
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.standalone_server = true;
    s.first_run.config = Some(client::Config {
        base_url: "http://192.168.1.4:8195".into(),
        token: Some("stored-test-token".into()),
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        expected_host_id: None,
        host_local: None,
        device: None,
    });
    s
}

#[test]
fn web_connect_another_device_pairs_through_pairing_create_not_the_token_link() {
    let clipboard = rune::clipboard::memory();
    let mut rt = standalone_web_about(true);
    rt.use_clipboard(&clipboard);
    assert!(shows(&rt, "Pair without GitHub"));
    assert!(rt.state.about.share.is_none(), "no reusable #token= share link is built");
    assert!(present(&rt, "device-trust-access-row"), "the card offers the access selector");

    let (call, payload) =
        last_call_of(&rt, WsRequestType::PairingCreate).expect("the card mints a single-use pairing code");
    assert_eq!(payload, json!({ "access": "full-control" }));
    reply_ok(
        &mut rt,
        call,
        json!({
            "url": "https://troupe.example/#pair=card-secret&host=host-1&key=fp-1",
            "expiresAt": 1_700_000_000_000_u64 + 120_000,
        }),
    );
    assert!(present(&rt, "device-trust-pairing-qr"));
    assert!(!shows(&rt, "card-secret"), "the pairing secret is never visible text");
    assert!(!shows(&rt, "stored-test-token"), "the shared token is never visible text");
    tap(&mut rt, "device-trust-pairing-copy");
    let copied = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(copied.contains("#pair=card-secret"), "Copy link copies the pairing URL");
    assert!(!copied.contains("#token="), "never the reusable token link");

    tap(&mut rt, "device-trust-access-view-only");
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
}

#[test]
fn web_connect_card_offers_full_control_only_when_the_share_link_admits_writes() {
    let mut rt = standalone_web_about(false);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).expect("pairing.create sent");
    assert_eq!(payload, json!({ "access": "view-only" }));
    let before = calls_of(&rt, WsRequestType::PairingCreate).len();
    tap(&mut rt, "device-trust-access-full-control");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), before);
}

#[test]
fn ready_full_control_code_is_reminted_view_only_when_policy_turns_view_only() {
    let clipboard = rune::clipboard::memory();
    let mut rt = standalone_web_about(true);
    rt.use_clipboard(&clipboard);
    let (call, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "full-control" }));
    reply_ok(
        &mut rt,
        call,
        json!({
            "url": "https://troupe.example/#pair=full-secret&host=host-1&key=fp-1",
            "expiresAt": 1_700_000_000_000_u64 + 120_000,
        }),
    );
    assert!(present(&rt, "device-trust-pairing-qr"));
    let before = calls_of(&rt, WsRequestType::PairingCreate).len();

    // Policy flips to view-only; this client's write admission is unchanged.
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": true }));
    assert_eq!(rt.state.first_run.writes, Writes::Admitted);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), before + 1, "a fresh code is minted");
    let (call, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
    assert!(!present(&rt, "device-trust-pairing-qr"), "the Full control QR is gone at once");
    assert!(!present(&rt, "device-trust-pairing-copy"), "Copy link cannot hand out the Full control code");
    assert!(rt.state.device_trust.pairing.url.is_none());

    reply_ok(
        &mut rt,
        call,
        json!({
            "url": "https://troupe.example/#pair=view-secret&host=host-1&key=fp-1",
            "expiresAt": 1_700_000_000_000_u64 + 120_000,
        }),
    );
    assert!(present(&rt, "device-trust-pairing-qr"));
    tap(&mut rt, "device-trust-pairing-copy");
    let copied = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(copied.contains("#pair=view-secret"), "QR and Copy link match View only");

    // The same view-only /health again does not churn codes.
    let settled = calls_of(&rt, WsRequestType::PairingCreate).len();
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": true }));
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), settled);
}

fn device_row(id: &str) -> Value {
    json!({
        "id": id,
        "name": "Phone",
        "platform": "iOS",
        "firstSeen": 1_000,
        "lastSeen": 2_000,
        "access": "view-only",
        "approval": "approved",
        "revoked": false,
        "origin": "paired",
        "compat": false,
        "requiresTokenRotation": false,
    })
}

fn pairing_ready(rt: &mut Runtime<State>, secret: &str) {
    let (call, _) = last_call_of(rt, WsRequestType::PairingCreate).expect("pairing.create sent");
    reply_ok(
        rt,
        call,
        json!({
            "url": format!("https://troupe.example/#pair={secret}&host=host-1&key=fp-1"),
            "expiresAt": 1_700_000_000_000_u64 + 120_000,
        }),
    );
}

#[test]
fn policy_off_then_view_only_then_unrestricted_reloads_the_list_and_mints_fresh_codes() {
    let mut rt = standalone_web_about(true);
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(&mut rt, list_call, json!([device_row("dev-a")]));
    assert!(rt.state.device_trust.list.has_loaded);
    assert_eq!(rt.state.device_trust.list.devices.len(), 1);
    rt.update_if(|s, _| {
        s.set_device_pairing_access(DeviceAccess::ViewOnly);
        true
    });
    settle(&mut rt);
    pairing_ready(&mut rt, "view-secret-1");
    assert!(present(&rt, "device-trust-pairing-qr"));

    // Off: rows and the loaded mark clear, and pairing shows the administrator notice.
    let lists = calls_of(&rt, WsRequestType::DevicesList).len();
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "off", "allowRemoteWrites": true }));
    assert!(rt.state.device_trust.list.devices.is_empty());
    assert!(!rt.state.device_trust.list.has_loaded, "a cleared list is not a loaded list");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::PolicyOff);
    assert!(!present(&rt, "device-trust-pairing-qr"));
    assert!(present(&rt, "device-trust-policy-off"));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), lists);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs);

    // View only again: the list reloads and a fresh View only code mints.
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": true }));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), lists + 1, "Paired devices reloads");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs + 1, "a fresh code mints");
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
    assert!(!present(&rt, "device-trust-policy-off"));
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(&mut rt, list_call, json!([device_row("dev-a")]));
    assert!(rt.state.device_trust.list.has_loaded);
    assert!(present(&rt, "remote-access-devices-card"), "Devices is back");
    pairing_ready(&mut rt, "view-secret-2");
    assert!(present(&rt, "device-trust-pairing-qr"));

    // Off again, then straight to unrestricted with Full control requested: the list reloads
    // and the fresh code carries Full control.
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "off", "allowRemoteWrites": true }));
    rt.update_if(|s, _| {
        s.device_trust.pairing.requested_access = DeviceAccess::FullControl;
        true
    });
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "unrestricted", "allowRemoteWrites": true }));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), lists + 2);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "full-control" }));

    // View only -> unrestricted keeps the list (still permitted) and re-mints at the new access.
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).unwrap();
    reply_ok(&mut rt, list_call, json!([device_row("dev-a")]));
    pairing_ready(&mut rt, "full-secret");
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": true }));
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
    pairing_ready(&mut rt, "view-secret-3");
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    health(&mut rt, json!({ "status": "ok", "remotePolicy": "unrestricted", "allowRemoteWrites": true }));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), lists + 2, "no reload while still permitted");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs + 1);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "full-control" }));
}

fn tunnel_reply(rt: &mut Runtime<State>, tag: crate::settings_server::AboutFetch, result: Result<Value, client::http::HttpError>) {
    rt.update_if(move |s, _| {
        s.about_fetched(tag.clone(), result.clone());
        true
    });
    settle(rt);
}

/// Desktop About with a Ready Full control code after a poll read `remoteWrites: true`.
fn desktop_full_control_code() -> Runtime<State> {
    use crate::settings_server::AboutFetch;
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(host_config());
    let mut rt = open_about_runtime(s);
    tunnel_reply(&mut rt, AboutFetch::TunnelHealth, Ok(json!({ "status": "ok", "remotePolicy": "unrestricted" })));
    tunnel_reply(&mut rt, AboutFetch::TunnelStatus, Ok(json!({ "tunnelRunning": true, "tunnelMode": { "mode": "quick" } })));
    assert!(rt.state.about.tunnel.share_pending, "the poll reads the host setting");
    tunnel_reply(&mut rt, AboutFetch::TunnelShare, Ok(json!({ "remoteWrites": true })));
    assert!(rt.state.about.host_allows_writes);
    pair_toggle(&mut rt);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "full-control" }));
    pairing_ready(&mut rt, "full-secret");
    assert!(present(&rt, "device-trust-pairing-qr"));
    rt
}

fn assert_downgraded_to_view_only(rt: &Runtime<State>, pairs_before: usize, why: &str) {
    assert!(!rt.state.about.host_allows_writes, "{why}: Full control fails closed");
    assert_eq!(calls_of(rt, WsRequestType::PairingCreate).len(), pairs_before + 1, "{why}: a fresh code mints");
    let (_, payload) = last_call_of(rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }), "{why}");
    assert!(!present(rt, "device-trust-pairing-qr"), "{why}: the Full control QR is gone");
    assert!(!present(rt, "device-trust-pairing-copy"), "{why}: Copy link cannot hand it out");
    assert!(rt.state.device_trust.pairing.url.is_none(), "{why}");
}

#[test]
fn desktop_poll_without_the_host_local_credential_downgrades_full_control() {
    let mut rt = desktop_full_control_code();
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    rt.update_if(|s, _| {
        if let Some(config) = s.first_run.config.as_mut() {
            config.host_local = Some(client::HostLocalCredential::new(|| None));
        }
        s.load_tunnel();
        true
    });
    settle(&mut rt);
    assert_downgraded_to_view_only(&rt, pairs, "credential lost");
}

#[test]
fn desktop_poll_whose_status_or_health_read_fails_downgrades_full_control() {
    use crate::settings_server::AboutFetch;
    use client::http::HttpError;
    let failures: [(&str, AboutFetch, Result<Value, HttpError>); 3] = [
        ("status fails", AboutFetch::TunnelStatus, Err(HttpError::Network("down".into()))),
        ("status config error", AboutFetch::TunnelStatus, Ok(json!({ "tunnelConfigError": "bad" }))),
        ("health fails", AboutFetch::TunnelHealth, Err(HttpError::Network("down".into()))),
    ];
    for (why, failing, result) in failures {
        let mut rt = desktop_full_control_code();
        let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
        rt.update_if(|s, _| {
            s.load_tunnel();
            true
        });
        if failing == AboutFetch::TunnelStatus {
            tunnel_reply(&mut rt, AboutFetch::TunnelHealth, Ok(json!({ "status": "ok", "remotePolicy": "unrestricted" })));
            tunnel_reply(&mut rt, AboutFetch::TunnelStatus, result);
        } else {
            tunnel_reply(&mut rt, AboutFetch::TunnelStatus, Ok(json!({ "tunnelRunning": true, "tunnelMode": { "mode": "quick" } })));
            tunnel_reply(&mut rt, AboutFetch::TunnelHealth, result);
        }
        assert!(!rt.state.about.tunnel.share_pending, "{why}: no share read ran");
        if failing == AboutFetch::TunnelHealth {
            // Health failing also leaves the policy unresolved, which closes pairing outright.
            assert!(!rt.state.about.host_allows_writes, "{why}");
            assert!(!present(&rt, "device-trust-pairing-qr"), "{why}");
            assert!(rt.state.device_trust.pairing.url.is_none(), "{why}");
        } else {
            assert_downgraded_to_view_only(&rt, pairs, why);
        }
    }
}

#[test]
fn resolve_device_trust_fails_closed_and_follows_the_right_write_source() {
    use crate::device_trust::{DeviceTrustInputs, resolve_device_trust};
    use model::device_trust::RemotePolicy;
    let base = DeviceTrustInputs {
        policy: RemotePolicy::Unrestricted,
        web: false,
        host_allows_writes: true,
        web_link_allows_writes: false,
        standalone: false,
        connect_card: false,
        requested_access: DeviceAccess::FullControl,
    };
    let r = resolve_device_trust(&base);
    assert!(r.list_allowed && r.pairing_allowed && r.can_full_control);
    assert_eq!(r.access, DeviceAccess::FullControl);
    for policy in [RemotePolicy::Off, RemotePolicy::Unresolved] {
        let r = resolve_device_trust(&DeviceTrustInputs { policy, ..base });
        assert!(!r.list_allowed && !r.pairing_allowed && !r.can_full_control);
        assert_eq!(r.access, DeviceAccess::ViewOnly);
    }
    let r = resolve_device_trust(&DeviceTrustInputs { policy: RemotePolicy::ViewOnly, ..base });
    assert!(r.list_allowed && r.pairing_allowed && !r.can_full_control);
    assert_eq!(r.access, DeviceAccess::ViewOnly);
    let r = resolve_device_trust(&DeviceTrustInputs { host_allows_writes: false, ..base });
    assert_eq!(r.access, DeviceAccess::ViewOnly, "desktop follows the host setting");
    let web = DeviceTrustInputs { web: true, ..base };
    assert_eq!(resolve_device_trust(&web).access, DeviceAccess::ViewOnly, "web ignores the host setting");
    let web = DeviceTrustInputs { web_link_allows_writes: true, ..web };
    let r = resolve_device_trust(&web);
    assert_eq!(r.access, DeviceAccess::FullControl);
    assert!(r.section_may_pair);
    assert!(!resolve_device_trust(&DeviceTrustInputs { standalone: true, ..web }).section_may_pair);
    let card = resolve_device_trust(&DeviceTrustInputs { connect_card: true, ..web });
    assert!(card.connect_card && !card.section_may_pair);
    assert!(!resolve_device_trust(&DeviceTrustInputs { connect_card: true, policy: RemotePolicy::Off, ..web }).connect_card);
}

#[test]
fn late_server_config_after_settings_closed_mints_nothing_and_reopening_about_mints_fresh() {
    let mut rt = open_about_runtime(standalone_web_state());
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    settle(&mut rt);
    server_config(&mut rt, true);
    assert!(!rt.state.device_trust.pairing_open, "a closed Settings opens no pairing panel");
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty(), "a late /server/config mints no code");

    // Reopened: the card mints; its request fails; About opened again starts a fresh request.
    rt.update_if(|s, _| {
        reopen_pairing(s);
        true
    });
    settle(&mut rt);
    server_config(&mut rt, true);
    let (call, _) = last_call_of(&rt, WsRequestType::PairingCreate).expect("the card mints");
    reply_err(&mut rt, call, "INTERNAL", "boom");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::Error);
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    rt.update_if(|s, _| {
        reopen_pairing(s);
        true
    });
    settle(&mut rt);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "nothing mints before this visit's config");
    server_config(&mut rt, true);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs + 1, "a fresh request, not the old error");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::Loading);
}

#[test]
fn reopening_about_waits_for_the_fresh_server_config_before_minting() {
    let mut rt = standalone_web_about(true);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).expect("the card mints");
    assert_eq!(payload, json!({ "access": "full-control" }));
    pairing_ready(&mut rt, "first-secret");
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    settle(&mut rt);
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();

    // Remote writes turned off elsewhere; About reopens with the cached config still saying on.
    rt.update_if(|s, _| {
        reopen_pairing(s);
        true
    });
    settle(&mut rt);
    assert!(rt.state.about.config.is_none(), "the cached config is dropped on remount");
    assert!(!rt.state.device_trust.pairing_open, "no card before the fresh config");
    assert!(!present(&rt, "device-trust-pairing-qr"));
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "nothing mints from the stale config");
    let config_requests = rt
        .state
        .about
        .sent
        .iter()
        .filter(|(tag, _)| matches!(tag, crate::settings_server::AboutFetch::ServerConfig))
        .count();
    assert_eq!(config_requests, 2, "reopening About requests /server/config again");

    server_config(&mut rt, false);
    let creates = calls_of(&rt, WsRequestType::PairingCreate);
    assert_eq!(creates.len(), pairs + 1, "one code, minted after the reply");
    assert!(
        creates[pairs..].iter().all(|(_, p)| *p == json!({ "access": "view-only" })),
        "no Full control code is ever requested after the reopen"
    );
}

#[test]
fn leaving_about_for_another_settings_page_stops_the_expiry_remint_and_returning_mints_fresh() {
    let mut rt = standalone_web_about(true);
    pairing_ready(&mut rt, "about-secret");
    assert!(rt.state.device_trust.pairing_open);
    rt.update_if(|s, _| {
        s.pick_page(crate::settings_view::Window::App, "preferences");
        true
    });
    settle(&mut rt);
    assert!(!rt.state.device_trust.pairing_open, "the panel unmounts with About");
    assert!(rt.state.device_trust.qr.is_none());
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();

    // Past expiry, still in Settings on another page: no replacement code.
    rt.update_if(|s, tx| {
        s.device_trust.now_ms_override = Some(1_700_000_000_000 + 130_000);
        s.device_trust_tick(130.0, tx);
        true
    });
    settle(&mut rt);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "no re-mint while About is hidden");

    // Back to About: a fresh code once this visit's config arrives.
    rt.update_if(|s, _| {
        s.pick_page(crate::settings_view::Window::App, crate::settings_remote_access::PAGE);
        s.remote_access_open_sheet();
        s.remote_access_choose(crate::settings_remote_access::AddChoice::Pair);
        true
    });
    settle(&mut rt);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs);
    server_config(&mut rt, true);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs + 1, "returning to About mints afresh");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::Loading);
}

#[test]
fn hiding_and_reopening_the_pairing_panel_resets_the_access_choice_to_its_default() {
    let mut rt = desktop_full_control_code();
    tap(&mut rt, "device-trust-access-view-only");
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
    pair_toggle(&mut rt);
    assert!(!rt.state.device_trust.pairing_open);
    pair_toggle(&mut rt);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "full-control" }), "a remounted panel starts at Full control");
    assert_eq!(rt.state.device_trust.pairing.requested_access, DeviceAccess::FullControl);

    // Not permitted Full control: the default narrows to View only.
    host_remote_writes(&mut rt, false);
    pair_toggle(&mut rt);
    pair_toggle(&mut rt);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
}

#[test]
fn server_policy_off_refusal_is_not_retried_until_a_resolved_input_changes() {
    let mut rt = standalone_web_about(true);
    let (call, _) = last_call_of(&rt, WsRequestType::PairingCreate).expect("the card mints");
    reply_err(&mut rt, call, "REMOTE_POLICY_OFF", "off");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::PolicyOff);
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    for _ in 0..3 {
        health(&mut rt, json!({ "status": "ok", "remotePolicy": "unrestricted", "allowRemoteWrites": true }));
    }
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "the same permitted policy does not retry");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::PolicyOff);

    health(&mut rt, json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": true }));
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs + 1, "a changed input retries");
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));
}

/// Drive a real multi-route `RacingWsClient` (the reload path for a saved host) to its
/// adopted winner and return the authenticated reply the app receives.
fn raced_reload_authenticated_reply() -> AuthenticatedReply {
    use std::sync::Arc;

    use client::device::{DeviceCredentialStore, MemoryDeviceStore, generate_device_key};
    use client::raced_ws::{RacingWsClient, RouteRaceConfig};
    use client::ws::WsClient;
    use client::{Effect, Event, Machine, SocketEvent};
    use model::remote::{SavedHostRoute, SavedRouteSource};
    use troupe_protocol::ws::RouteKind;

    let route = |url: &str, kind| SavedHostRoute {
        url: url.into(),
        kind,
        source: SavedRouteSource::Advertised,
        first_seen_at: 1,
        last_seen_at: 1,
    };
    let store = Arc::new(MemoryDeviceStore::new());
    let mut record = generate_device_key().unwrap();
    record.host_public_spki = Some("spki-1".into());
    record.credential = Some("device-credential".into());
    record.device_id = Some("dev-self".into());
    store.save("host-1", &record);
    let device = client::DeviceAuth::new(store);
    assert!(device.restore("host-1"));
    let inner = WsClient::new(client::Config {
        base_url: "http://127.0.0.1:1".into(),
        token: None,
        device_id: "d".into(),
        client_instance_id: "i".into(),
        seed: 0,
        expected_host_id: None,
        host_local: None,
        device: Some(device),
    });
    let mut racer = RacingWsClient::new(
        inner,
        Some(RouteRaceConfig {
            host_id: "host-1".into(),
            public_spki: "spki-1".into(),
            routes: vec![
                route("http://192.168.1.20:8080", RouteKind::Lan),
                route("https://tunnel.example.com", RouteKind::Tunnel),
            ],
            page_protocol: None,
            last_successful_url: None,
            authenticate_payload: Arc::new(|_| Ok(json!({ "version": 2, "credential": "c", "signature": "s" }))),
        }),
    );
    let mut probe = None;
    let mut outputs = Vec::new();
    let mut run = |racer: &mut RacingWsClient, event, now, probe: &mut Option<client::Attempt>| {
        for effect in racer.step(event, now) {
            match effect {
                Effect::Open { socket, .. } => *probe = Some(socket),
                Effect::Output(output) => outputs.push(output),
                _ => {}
            }
        }
    };
    run(&mut racer, Event::Start, 0.0, &mut probe);
    run(&mut racer, Event::Tick, 0.25, &mut probe);
    let socket = probe.expect("the second route opens a probe");
    let challenge = json!({
        "sid": null, "seq": 0, "type": "authChallenge",
        "payload": { "version": 2, "hostId": "host-1", "publicSpki": "spki-1", "nonce": "n", "expiresAt": 30_000, "carrier": "ws" }
    });
    run(&mut racer, Event::Socket(SocketEvent::Text(socket, challenge.to_string())), 0.3, &mut probe);
    let reply = json!({
        "id": "route-probe-authenticate", "ok": true,
        "payload": {
            "version": 2,
            "host": { "id": "host-1", "displayName": "Host", "publicSpki": "spki-1", "generation": 1 },
            "device": { "id": "dev-self", "approval": "approved", "access": "full-control" },
            "capabilities": { "write": true, "hostLocal": false }
        }
    });
    run(&mut racer, Event::Socket(SocketEvent::Text(socket, reply.to_string())), 0.35, &mut probe);
    drop(run);
    outputs
        .into_iter()
        .find_map(|output| match output {
            Output::Authenticated(reply) => Some(reply),
            _ => None,
        })
        .expect("the adopted route authenticates")
}

#[test]
fn own_row_after_a_raced_reload_shows_this_device_and_the_self_revoke_dialog() {
    let reply = raced_reload_authenticated_reply();
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.gate = Gate::Ok;
    s.first_run.auth = AuthGate::Ok;
    s.first_run.writes = Writes::Admitted;
    s.first_run.remote_policy = Some("unrestricted".into());
    s.apply(Output::Authenticated(reply));
    let mut rt = open_about_runtime(s);

    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("the list loads");
    let mut own = device_row("dev-self");
    own["name"] = json!("This Browser");
    own["access"] = json!("full-control");
    reply_ok(&mut rt, list_call, json!([own, device_row("dev-other")]));
    settle(&mut rt);
    assert!(shows(&rt, "This device"), "the browser's own row is badged after a raced reload");

    remove(&mut rt, "dev-self");
    assert!(rt.state.overlays.is_open(REVOKE_CONFIRM));
    assert!(shows(&rt, "Remove This Browser?"));
}

fn server_config_requests(rt: &Runtime<State>) -> usize {
    rt.state
        .about
        .sent
        .iter()
        .filter(|(tag, _)| matches!(tag, crate::settings_server::AboutFetch::ServerConfig))
        .count()
}

#[test]
fn reopening_about_with_the_previous_server_config_in_flight_requests_afresh_and_ignores_the_old_reply() {
    let mut rt = open_about_runtime(standalone_web_state());
    assert_eq!(server_config_requests(&rt), 1);
    let first = rt.state.about.config_generation;
    rt.update_if(|s, _| {
        s.close_settings();
        true
    });
    settle(&mut rt);
    rt.update_if(|s, _| {
        reopen_pairing(s);
        true
    });
    settle(&mut rt);
    assert_eq!(server_config_requests(&rt), 2, "the reopened page starts its own /server/config request");
    let second = rt.state.about.config_generation;
    assert_ne!(first, second);

    // The previous visit's reply (remote writes still on) lands first: it mints nothing.
    rt.update_if(move |s, _| {
        s.about_server_config_fetched(first, Ok(standalone_server_config(true)));
        true
    });
    settle(&mut rt);
    assert!(rt.state.about.config.is_none(), "a superseded reply is ignored");
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty(), "nothing mints from the old request");

    // This visit's reply (writes turned off elsewhere) mints the first code, View only.
    rt.update_if(move |s, _| {
        s.about_server_config_fetched(second, Ok(standalone_server_config(false)));
        true
    });
    settle(&mut rt);
    let creates = calls_of(&rt, WsRequestType::PairingCreate);
    assert_eq!(creates.len(), 1, "one code, minted from this visit's reply");
    assert_eq!(creates[0].1, json!({ "access": "view-only" }));
}

fn assert_closing_settings_stops_the_remint(close: impl Fn(&mut State) + 'static, how: &str) {
    let mut rt = standalone_web_about(true);
    pairing_ready(&mut rt, "about-secret");
    assert!(rt.state.device_trust.pairing_open);
    rt.update_if(move |s, _| {
        close(s);
        true
    });
    settle(&mut rt);
    assert!(!rt.state.overlays.is_open(crate::settings_view::APP), "{how} closes Settings");
    assert!(!rt.state.device_trust.pairing_open, "{how} unmounts the pairing panel");
    assert!(rt.state.device_trust.qr.is_none(), "{how} drops the QR");
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    rt.update_if(|s, tx| {
        s.device_trust.now_ms_override = Some(1_700_000_000_000 + 130_000);
        s.device_trust_tick(130.0, tx);
        true
    });
    settle(&mut rt);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "no hidden re-mint after {how}");
}

#[test]
fn closing_settings_by_escape_back_or_overlay_close_stops_the_pairing_expiry_remint() {
    assert_closing_settings_stops_the_remint(
        |s| {
            while s.overlays.is_open(crate::settings_view::APP) && s.close_top() {}
        },
        "Escape / Back",
    );
    assert_closing_settings_stops_the_remint(|s| s.close(crate::settings_view::APP), "the generic overlay close");
}

/// #2562, #2840: the desktop pairs through the shared device-trust panel in Add a device >
/// Pair without GitHub (single-use `pairing.create`, access selector, host-writes gating),
/// never the reusable `#token=` link, and only while a web address gives it a route.
#[test]
fn desktop_pair_without_github_pairs_through_pairing_create_not_the_token_link() {
    use crate::settings_server::AboutFetch;
    let clipboard = rune::clipboard::memory();
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(client::Config { token: Some("stored-test-token".into()), ..host_config() });
    let mut rt = open_about_runtime(s);
    rt.use_clipboard(&clipboard);
    pair_toggle(&mut rt);
    let stable = json!({
        "tunnelRunning": true,
        "tunnelMode": { "mode": "external", "url": "https://stable.example.com" },
        "tunnel": "https://stable.example.com",
    });
    tunnel_reply(&mut rt, AboutFetch::TunnelHealth, Ok(json!({ "status": "ok", "remotePolicy": "unrestricted" })));
    tunnel_reply(&mut rt, AboutFetch::TunnelStatus, Ok(stable.clone()));
    assert!(calls_of(&rt, WsRequestType::PairingCreate).is_empty(), "waits for the host's remote-writes setting");
    tunnel_reply(
        &mut rt,
        AboutFetch::TunnelShare,
        Ok(json!({ "remoteWrites": true, "tunnelRunning": true, "tunnel": "https://stable.example.com#token=stored-test-token" })),
    );
    assert!(rt.state.about.share.is_none(), "no reusable #token= share link is built");
    assert!(rt.state.about.qr.is_none());
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), 1, "one single-use code");
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "full-control" }), "the host permits Full control");
    assert!(present(&rt, "remote-access-pair-panel"));
    assert!(present(&rt, "device-trust-access-row"), "the panel offers the access selector");

    pairing_ready(&mut rt, "tunnel-secret");
    assert!(present(&rt, "device-trust-pairing-qr"));
    assert!(!shows(&rt, "tunnel-secret"), "the pairing secret is never visible text");
    assert!(!shows(&rt, "stored-test-token"), "the shared token is never visible text");
    tap(&mut rt, "device-trust-pairing-copy");
    let copied = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(copied.contains("#pair=tunnel-secret"), "Copy link copies the pairing URL");
    assert!(!copied.contains("#token="), "never the reusable token link");

    // The same status on the next poll keeps the code.
    tunnel_reply(&mut rt, AboutFetch::TunnelStatus, Ok(stable));
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), 1);

    // The host turns remote writes off: the card re-mints View only, as the other surfaces do.
    host_remote_writes(&mut rt, false);
    let (_, payload) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    assert_eq!(payload, json!({ "access": "view-only" }));

    // The address stops: the panel unmounts, says why, and mints nothing more.
    tunnel_reply(&mut rt, AboutFetch::TunnelStatus, Ok(json!({ "tunnelRunning": false, "tunnelMode": { "mode": "quick" } })));
    assert!(!rt.state.device_trust.pairing_open);
    assert!(!present(&rt, "remote-access-pair-panel"));
    assert!(shows(&rt, "Turn on a web address first."));
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    device_tick(&mut rt, 500.0);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs);
}

/// #2614 (1): a policy downgrade that hides Paired devices' pairing panel unmounts it, so it
/// stops minting (React unmounts `ServerQrPanel`).
#[test]
fn a_policy_downgrade_unmounts_the_hidden_paired_devices_panel_and_stops_minting() {
    let mut rt = web_about(false, DeviceAccess::FullControl);
    pair_toggle(&mut rt);
    pairing_ready(&mut rt, "shared-secret");
    assert!(present(&rt, "device-trust-pairing-qr"));
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();

    health(&mut rt, json!({ "status": "ok", "remotePolicy": "view-only", "allowRemoteWrites": true }));
    assert!(!present(&rt, "device-trust-pair-toggle"), "view-only hides Pair a device");
    assert!(!rt.state.device_trust.pairing_open, "the hidden panel unmounts");
    assert!(rt.state.device_trust.pairing.url.is_none());
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "no replacement code while hidden");

    // Past the old code's expiry: still nothing.
    device_tick(&mut rt, 500.0);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "no expiry re-mint while hidden");
}

/// #2614 (2): selecting About in the Settings nav while About is shown keeps the mounted
/// panel: no new `/server/config`, no re-mint, and the access choice stays.
#[test]
fn selecting_about_again_keeps_a_ready_code_and_its_access_choice() {
    let mut rt = standalone_web_about(true);
    pairing_ready(&mut rt, "full-secret");
    tap(&mut rt, "device-trust-access-view-only");
    pairing_ready(&mut rt, "view-secret");
    assert!(present(&rt, "device-trust-pairing-qr"));
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    let configs = server_config_requests(&rt);

    rt.update_if(|s, _| {
        s.pick_page(crate::settings_view::Window::App, crate::settings_remote_access::PAGE);
        true
    });
    settle(&mut rt);
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "no re-mint");
    assert_eq!(server_config_requests(&rt), configs, "the server config is not reloaded");
    assert!(rt.state.about.config.is_some());
    assert_eq!(rt.state.device_trust.pairing.requested_access, DeviceAccess::ViewOnly, "the access choice stays");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::Ready);
    assert!(present(&rt, "device-trust-pairing-qr"), "the ready QR stays");
}

/// #2614 (3): a New code request in flight does not pause the countdown. At the old code's
/// expiry its QR and Copy link go and a fresh code is requested; the late reply is dropped.
#[test]
fn the_countdown_expires_the_old_code_while_a_new_code_is_in_flight() {
    let mut rt = desktop_full_control_code();
    tap(&mut rt, "device-trust-pairing-regenerate");
    assert!(rt.state.device_trust.pairing.regenerating);
    let (late_call, _) = last_call_of(&rt, WsRequestType::PairingCreate).unwrap();
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    let pairing = &rt.state.device_trust.pairing;
    let expiry = (pairing.received_mono_ms.unwrap() + pairing.lifetime_ms) as f64 / 1_000.0;

    assert!(poll(&mut rt, expiry - 30.0), "the countdown keeps ticking while the request is in flight");
    settle(&mut rt);
    assert!(shows(&rt, "Expires in 0:30"));

    assert!(poll(&mut rt, expiry + 0.1), "the expiry marks the frame changed");
    settle(&mut rt);
    assert!(rt.state.device_trust.pairing.url.is_none(), "the expired code is gone");
    assert!(!present(&rt, "device-trust-pairing-qr"), "its QR is gone");
    assert!(!present(&rt, "device-trust-pairing-copy"), "Copy link cannot hand it out");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs + 1, "a fresh code is requested");

    // The reply to the earlier New code arrives late: it answers a superseded request.
    reply_ok(
        &mut rt,
        late_call,
        json!({
            "url": "https://troupe.example/#pair=late-secret&host=host-1&key=fp-1",
            "expiresAt": 1_700_000_000_000_u64 + 120_000,
        }),
    );
    assert!(rt.state.device_trust.pairing.url.is_none(), "the superseded reply is dropped");
    pairing_ready(&mut rt, "fresh-secret");
    assert!(present(&rt, "device-trust-pairing-qr"));
}

/// Picking the access option already in effect keeps the code and its expiry (React only
/// re-runs `pairing.create` when `effectiveAccess` changes).
#[test]
fn picking_the_selected_access_again_keeps_the_code() {
    let mut rt = desktop_full_control_code();
    let pairs = calls_of(&rt, WsRequestType::PairingCreate).len();
    let url = rt.state.device_trust.pairing.url.clone();
    let remaining = rt.state.device_trust.pairing.remaining_ms;
    tap(&mut rt, "device-trust-access-full-control");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs, "no new code");
    assert_eq!(rt.state.device_trust.pairing.status, model::device_trust::PairingStatus::Ready);
    assert_eq!(rt.state.device_trust.pairing.url, url);
    assert_eq!(rt.state.device_trust.pairing.remaining_ms, remaining);
    assert!(present(&rt, "device-trust-pairing-qr"), "the QR stays");

    // Switching to View only still mints.
    tap(&mut rt, "device-trust-access-view-only");
    assert_eq!(calls_of(&rt, WsRequestType::PairingCreate).len(), pairs + 1);
}

fn approved_device(id: &str, name: &str, access: &str, now_ms: u64) -> Value {
    json!({
        "id": id,
        "name": name,
        "platform": "iOS",
        "firstSeen": now_ms - 600_000,
        "lastSeen": now_ms - 180_000,
        "access": access,
        "approval": "approved",
        "revoked": false
    })
}

fn desktop_about_with_policy(policy: &str) -> Runtime<State> {
    let mut s = loaded();
    s.device_trust.now_ms_override = Some(1_700_000_000_000);
    s.first_run.remote_policy = Some(policy.into());
    s.first_run.config = Some(host_config());
    s.about.host_allows_writes = true;
    open_about_runtime(s)
}

/// A device's access menu, then its Full control (`0`) or View only (`1`) item.
fn pick_access(rt: &mut Runtime<State>, id: &str, item: usize) {
    tap(rt, &format!("device-access-{id}"));
    tap(rt, &format!("remote-access-device-access-{id}-item{item}"));
}

#[test]
fn change_access_sends_devices_set_access_both_ways_and_refreshes() {
    let mut rt = desktop_about();
    let now_ms = 1_700_000_000_000_u64;
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(
        &mut rt,
        list_call,
        json!([
            approved_device("dev-viewer", "Pocket Phone", "view-only", now_ms),
            approved_device("dev-full", "Studio iPad", "full-control", now_ms),
        ]),
    );
    // The access menu's button reads the device's access; picking the access a device already
    // has sends nothing.
    assert!(shows(&rt, "View only") && shows(&rt, "Full control"));
    pick_access(&mut rt, "dev-full", 0);
    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty());
    tap(&mut rt, "device-access-dev-viewer");
    assert!(shows(&rt, "Prompt agents, run commands and edit files."), "each choice says what it allows");
    assert!(shows(&rt, "Watch chats and terminals, browse files."));
    tap(&mut rt, "remote-access-device-access-dev-viewer-item0");
    let (call, payload) =
        last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access sent");
    assert_eq!(payload, json!({ "deviceId": "dev-viewer", "access": "full-control" }));
    let lists_before = calls_of(&rt, WsRequestType::DevicesList).len();
    reply_ok(&mut rt, call, approved_device("dev-viewer", "Pocket Phone", "full-control", now_ms));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesList).len(), lists_before + 1, "list refreshes");
    // The returned device lands in its row before the refresh replies, so View only lowers it.
    let row = rt.state.device_trust.list.devices.iter().find(|d| d.id == "dev-viewer").unwrap();
    assert_eq!(row.access, DeviceAccess::FullControl);
    assert!(!rt.state.device_trust.list.is_busy("dev-viewer"));
    pick_access(&mut rt, "dev-viewer", 1);
    let (_, payload) =
        last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access sent");
    assert_eq!(payload, json!({ "deviceId": "dev-viewer", "access": "view-only" }));

    pick_access(&mut rt, "dev-full", 1);
    let (_, payload) =
        last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access sent");
    assert_eq!(payload, json!({ "deviceId": "dev-full", "access": "view-only" }));
}

/// With "Let my devices make changes" off every device is view only, so the access menus are
/// off under one line whose Change link opens Advanced on the switch.
#[test]
fn the_host_switch_off_disables_every_access_menu_under_one_line() {
    let mut rt = desktop_about();
    let now_ms = 1_700_000_000_000_u64;
    rt.update_if(|s, _| {
        s.troupe_connect.notice_host_writes = Some(false);
        true
    });
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(&mut rt, list_call, json!([approved_device("dev-viewer", "Pocket Phone", "full-control", now_ms)]));
    assert!(shows(&rt, "All devices are view only while this is off."));
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("device-access-dev-viewer")).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Access for Pocket Phone: View only"), "a full-control device shows View only");
    tap(&mut rt, "device-access-dev-viewer");
    assert!(!rt.state.overlays.is_open("remote-access-device-access-dev-viewer"), "the menu stays shut");
    assert!(!present(&rt, "remote-access-device-access-dev-viewer-item0"));
    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty());
    tap(&mut rt, "remote-access-devices-writes-change");
    assert!(rt.state.settings_ui.open.contains(&crate::settings_remote_access::ADVANCED));
    assert!(rt.state.remote_access_pulsing(model::remote_access::anchor::DEVICE_WRITES));
    settle(&mut rt);
    tap(&mut rt, "remote-access-device-writes-switch");
    let sent = rt.state.troupe_connect.sent.last().map(|(_, r)| (r.path.clone(), r.body.clone()));
    assert_eq!(sent, Some(("/server/remote-writes".into(), Some(json!({ "allowWrites": true })))));
}

#[test]
fn change_access_to_full_control_is_disabled_with_admin_text_under_view_only_policy() {
    let mut rt = desktop_about_with_policy("view-only");
    let now_ms = 1_700_000_000_000_u64;
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(
        &mut rt,
        list_call,
        json!([
            approved_device("dev-viewer", "Pocket Phone", "view-only", now_ms),
            approved_device("dev-full", "Studio iPad", "full-control", now_ms),
        ]),
    );
    // Under an administrator view-only policy every access menu is off, under one line with no
    // Change link.
    assert!(shows(&rt, "Set to view only by your administrator."));
    assert!(!present(&rt, "remote-access-devices-writes-change"));
    for id in ["dev-viewer", "dev-full"] {
        tap(&mut rt, &format!("device-access-{id}"));
        assert!(!rt.state.overlays.is_open(&format!("remote-access-device-access-{id}")), "{id}: the menu stays shut");
    }
    // The state guard refuses too, whatever the view does.
    rt.update_if(|s, _| {
        s.set_device_access("dev-viewer", DeviceAccess::FullControl);
        true
    });
    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty());
}

#[test]
fn change_this_device_to_view_only_asks_for_confirmation_first() {
    use crate::device_trust_access::ACCESS_CONFIRM;
    let mut rt = desktop_about();
    let now_ms = 1_700_000_000_000_u64;
    rt.update_if(|s, _| {
        s.device_trust.list.current_device_id = Some("dev-self".into());
        true
    });
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    reply_ok(
        &mut rt,
        list_call,
        json!([
            approved_device("dev-self", "Studio iPad", "full-control", now_ms),
            approved_device("dev-other", "Pocket Phone", "full-control", now_ms),
        ]),
    );

    // Another device's downgrade still sends at once.
    pick_access(&mut rt, "dev-other", 1);
    assert!(!rt.state.overlays.is_open(ACCESS_CONFIRM));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesSetAccess).len(), 1);

    // This device's downgrade stages the confirmation and sends nothing.
    pick_access(&mut rt, "dev-self", 1);
    assert!(rt.state.overlays.is_open(ACCESS_CONFIRM));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesSetAccess).len(), 1);
    assert!(shows(&rt, "Change this device to View only?"));
    assert!(shows(
        &rt,
        "Warning: Studio iPad is this device. Changing it to View only will reconnect your session and remove its full control, including managing paired devices. Only another full-control device can change it back."
    ));

    // Cancel sends nothing.
    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(ACCESS_CONFIRM));
    assert_eq!(calls_of(&rt, WsRequestType::DevicesSetAccess).len(), 1);

    // Confirm sends view-only and closes on success.
    pick_access(&mut rt, "dev-self", 1);
    tap(&mut rt, "confirm");
    let (call, payload) =
        last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access sent");
    assert_eq!(payload, json!({ "deviceId": "dev-self", "access": "view-only" }));
    assert!(rt.state.overlays.is_open(ACCESS_CONFIRM), "stays open while in flight");
    reply_ok(&mut rt, call, approved_device("dev-self", "Studio iPad", "view-only", now_ms));
    assert!(!rt.state.overlays.is_open(ACCESS_CONFIRM));
}

#[test]
fn a_legacy_compatibility_device_gets_no_access_menu() {
    let mut rt = desktop_about();
    let now_ms = 1_700_000_000_000_u64;
    let (list_call, _) = last_call_of(&rt, WsRequestType::DevicesList).expect("devices.list on open");
    let mut compat = approved_device("dev-compat", "Legacy Browser", "full-control", now_ms);
    compat["origin"] = json!("compat");
    compat["compat"] = json!(true);
    compat["requiresTokenRotation"] = json!(true);
    reply_ok(
        &mut rt,
        list_call,
        json!([compat, approved_device("dev-viewer", "Pocket Phone", "view-only", now_ms)]),
    );
    // An old access link joins the one old access link row instead of a row of its own.
    assert!(!present(&rt, "device-row-dev-compat"));
    assert!(!present(&rt, "device-access-dev-compat"));
    assert!(present(&rt, "remote-access-devices-legacy"));
    // The state guard refuses too, whatever the view does.
    let device = rt.state.device_trust.list.devices.iter().find(|d| d.id == "dev-compat").unwrap().clone();
    rt.update_if(|s, _| {
        s.request_device_access_change(device.clone());
        true
    });
    assert!(calls_of(&rt, WsRequestType::DevicesSetAccess).is_empty());

    // Signed devices keep the menu; a host refusal shows the legacy copy.
    pick_access(&mut rt, "dev-viewer", 0);
    let (call, _) =
        last_call_of(&rt, WsRequestType::DevicesSetAccess).expect("devices.set_access sent");
    reply_err(&mut rt, call, "DEVICE_ACCESS_COMPAT_UNSUPPORTED", "legacy device");
    assert!(shows(&rt, "Legacy token clients keep their access. To change it, revoke this device, then sign in to Troupe Connect on it."));
}
