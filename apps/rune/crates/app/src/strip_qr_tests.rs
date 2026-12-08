use client::ws::Command;
use serde_json::json;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::strip_qr::{self, Face};
use crate::tests::{present, runtime_at};

#[test]
fn the_server_qr_shows_on_the_web_standalone_client_only() {
    assert!(strip_qr::show_server_qr(true, true));
    assert!(!strip_qr::show_server_qr(true, false));
    assert!(!strip_qr::show_server_qr(false, true));
    assert!(!strip_qr::show_server_qr(false, false));
}

#[test]
fn opening_the_strip_qr_asks_for_a_pairing_code() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.first_run.standalone_server = true;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.toggle_strip_qr();
    });
    assert!(rt.state.strip_qr.open);
    assert!(rt.state.sync.sent.iter().any(|command| matches!(
        command,
        Command::Call { kind, payload, .. } if *kind == WsRequestType::PairingCreate && payload["access"] == "full-control"
    )));
    assert!(
        !present(&rt, "tool-strip-server-qr"),
        "the desktop app hides the button"
    );
    rt.update(|s, _| s.close_strip_qr());
    assert!(!rt.state.strip_qr.open);
    assert!(rt.state.strip_qr.face() == Face::Closed);
}

#[test]
fn a_refused_pairing_says_the_listener_is_missing() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.strip_qr.open = true;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.strip_pairing_replied(Err(WsError {
            code: "PAIRING_UNAVAILABLE".into(),
            message: "no LAN listener or tunnel is sharing this host".into(),
            details: None,
        }));
    });
    rt.frame(0.016);
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Connect another device"));
    assert!(tree.contains("Pairing is unavailable until a LAN listener or tunnel is running."));
    assert!(tree.contains("Access"));
    assert!(tree.contains("View only"));
    assert!(tree.contains("Full control"));
    assert!(tree.contains("Try again"));
}

#[test]
fn a_ready_code_shows_the_origin_and_not_the_fragment() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.strip_qr.open = true;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.strip_pairing_replied(Ok(Some(json!({
            "url": "https://host.example/#pair=secret",
            "expiresAt": 4_000_000_000_000u64
        }))));
    });
    rt.frame(0.016);
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("https://host.example/"), "{tree}");
    assert!(
        !tree.contains("pair=secret"),
        "the one-time code stays out of the tree"
    );
    assert!(tree.contains("Expires in"));
    assert_eq!(rt.state.strip_qr.face(), Face::Ready);
}
