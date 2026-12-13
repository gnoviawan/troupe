use client::ws::Command;
use model::setup::{Answers, Writes};
use serde_json::json;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::first_run::{Ask, Gate};
use crate::strip_qr::{self, Face};
use crate::tests::{present, runtime_at};

fn writes_config(allow_remote_writes: bool) -> Answers {
    Answers {
        host: "0.0.0.0".into(),
        port: Some(8195.0),
        sessions_dir: "/s".into(),
        projects_file: "/p.json".into(),
        allow_remote_writes,
        update_channel: None,
        update_interval_secs: Some(21600.0),
    }
}

fn code_body() -> serde_json::Value {
    json!({
        "url": "https://host.example/#pair=secret",
        "expiresAt": 4_000_000_000_000u64
    })
}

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
        s.about.host_allows_writes = true;
        s.about.config = Some(writes_config(true));
        s.toggle_strip_qr();
    });
    assert!(rt.state.strip_qr.open);
    assert!(rt.state.session.sync.sent.iter().any(|command| matches!(
        command,
        Command::Call { kind, payload, ledgered, .. } if *ledgered && *kind == WsRequestType::PairingCreate && payload["access"] == "full-control"
    )));
    #[cfg(not(target_arch = "wasm32"))]
    assert!(
        !present(&rt, "tool-strip-server-qr"),
        "the desktop app hides the button"
    );
    rt.update(|s, _| s.close_strip_qr());
    assert!(!rt.state.strip_qr.open);
    assert!(rt.state.strip_qr.face() == Face::Closed);
}

#[test]
fn a_web_strip_without_server_config_asks_for_view_only() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.first_run.gate = Gate::Ok;
        s.first_run.writes = Writes::Admitted;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.about.host_allows_writes = true;
        s.about.config = None;
        s.toggle_strip_qr();
    });
    assert!(rt.state.session.sync.sent.iter().any(|command| matches!(
        command,
        Command::Call { kind, payload, ledgered, .. } if *ledgered && *kind == WsRequestType::PairingCreate && payload["access"] == "view-only"
    )));
}

#[test]
fn a_loopback_page_uses_the_configured_write_flag() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.first_run.gate = Gate::Ok;
        s.first_run.writes = Writes::Admitted;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.about.config = Some(writes_config(false));
        s.toggle_strip_qr();
    });
    assert!(
        rt.state.session.sync.sent.iter().any(|command| matches!(
            command,
            Command::Call { kind, payload, ledgered, .. }
                if *ledgered && *kind == WsRequestType::PairingCreate && payload["access"] == "view-only"
        )),
        "loopback health admission does not enable Full control"
    );

    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.first_run.gate = Gate::Ok;
        s.first_run.writes = Writes::Refused;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.about.config = Some(writes_config(true));
        s.toggle_strip_qr();
    });
    assert!(rt.state.session.sync.sent.iter().any(|command| matches!(
        command,
        Command::Call { kind, payload, ledgered, .. } if *ledgered && *kind == WsRequestType::PairingCreate && payload["access"] == "full-control"
    )));
}

#[test]
fn a_refused_pairing_says_the_listener_is_missing() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.strip_qr.open = true;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.strip_pairing_replied(
            0,
            Err(WsError {
                code: "PAIRING_UNAVAILABLE".into(),
                message: "no LAN listener or tunnel is sharing this host".into(),
                details: None,
            }),
        );
    });
    rt.frame(0.016);
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Connect another device"));
    assert!(tree.contains("Pairing is unavailable until a LAN listener or tunnel is running. While End-to-end encrypted relay only is on in Troupe Connect, sign in to Troupe Connect on the other device instead."));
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
        s.strip_pairing_replied(0, Ok(Some(code_body())));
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

#[test]
fn a_stale_pairing_reply_does_not_replace_the_open_code() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.strip_qr.open = true;
        s.first_run.remote_policy = Some("unrestricted".into());
        s.strip_pairing_replied(4, Ok(Some(code_body())));
        assert_ne!(s.strip_qr.face(), Face::Ready);
        s.strip_pairing_replied(0, Ok(Some(code_body())));
        assert_eq!(s.strip_qr.face(), Face::Ready);
    });
}

#[test]
fn a_full_control_reply_is_dropped_when_only_view_only_is_allowed() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.first_run.remote_policy = Some("unrestricted".into());
        s.about.host_allows_writes = true;
        s.about.config = Some(writes_config(true));
        s.toggle_strip_qr();
        s.first_run.gate = Gate::Ok;
        s.about.config = Some(writes_config(false));
        s.strip_pairing_replied(1, Ok(Some(code_body())));
        assert_ne!(s.strip_qr.face(), Face::Ready);
        assert!(s.session.sync.sent.iter().any(|command| matches!(
            command,
            Command::Call { kind, payload, ledgered, .. }
                if *ledgered && *kind == WsRequestType::PairingCreate && payload["access"] == "view-only"
        )));
    });
    rt.frame(0.016);
    let tree = rt.accessibility_json().to_string();
    assert!(
        !tree.contains("pair=secret"),
        "a full-control URL is not shown under a view-only panel"
    );
    assert!(
        !tree.contains("grants full control"),
        "the warning follows the access that is allowed now"
    );
}

#[test]
fn a_clock_ahead_of_the_host_keeps_one_pairing_lifetime() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.strip_qr.open = true;
        s.now = 50.0;
        s.strip_pairing_replied(
            0,
            Ok(Some(json!({
                "url": "https://host.example/",
                "expiresAt": 0
            }))),
        );
        assert_eq!(s.strip_qr.face(), Face::Ready);
        let (changed, wake) = s.strip_qr_tick();
        assert!(
            !changed,
            "a code the host clock still has does not expire on receipt"
        );
        assert_eq!(s.strip_qr.face(), Face::Ready);
        let due = wake.expect("the countdown registers a wake");
        assert!(due > s.now && due - s.now <= 120.0);
    });
}

#[test]
fn the_countdown_wakes_when_the_shown_second_changes() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.strip_qr.open = true;
        s.now = 10.0;
        s.strip_pairing_replied(0, Ok(Some(code_body())));
        let (changed, wake) = s.strip_qr_tick();
        assert!(!changed);
        assert!(wake.is_some());
        s.now += 1.1;
        let (changed, wake) = s.strip_qr_tick();
        assert!(changed, "the next displayed second redraws");
        assert!(wake.is_some());
    });
}

#[test]
fn an_open_checking_panel_resumes_when_policy_is_known() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.first_run.remote_policy = None;
        s.toggle_strip_qr();
        assert_eq!(s.strip_qr.face(), Face::Checking);
        assert!(!s.session.sync.sent.iter().any(|command| matches!(
            command,
            Command::Call { kind, .. } if *kind == WsRequestType::PairingCreate
        )));
        s.first_run.remote_policy = Some("unrestricted".into());
        s.about.host_allows_writes = true;
        s.about.config = Some(writes_config(true));
        let (changed, _) = s.strip_qr_tick();
        assert!(changed);
        assert!(s.session.sync.sent.iter().any(|command| matches!(
            command,
            Command::Call { kind, .. } if *kind == WsRequestType::PairingCreate
        )));
    });
    rt.frame(0.016);
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Try again") || tree.contains("Creating pairing code"));
}

#[test]
fn checking_can_ask_for_health_again() {
    let mut rt = runtime_at((1280.0, 800.0));
    rt.update(|s, _| {
        s.first_run.remote_policy = None;
        s.toggle_strip_qr();
    });
    rt.frame(0.016);
    assert!(rt.accessibility_json().to_string().contains("Try again"));
    rt.update(|s, _| s.request_health());
    assert!(
        rt.state
            .first_run
            .sent
            .iter()
            .any(|(ask, _)| matches!(ask, Ask::Health))
    );
}
