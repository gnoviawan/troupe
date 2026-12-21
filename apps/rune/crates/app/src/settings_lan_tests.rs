//! Remote access → Advanced → Same Wi-Fi (React `ConnectionGroup` `lan` row): read from the share status,
//! changed with `listeners_set_lan` over the host-local `/ws`, drawn on the desktop only.

use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::device_trust_tests::{host_config, last_call_of};
use crate::settings_lan::LanUi;
use crate::settings_server::AboutFetch;
use crate::tests::{loaded, present, runtime_with, tap};

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

fn lan_status(on: bool) -> serde_json::Value {
    if on {
        json!({ "remoteWrites": true, "lan": { "port": 8080, "urls": ["http://192.168.1.5:8080/#token=secret"] } })
    } else {
        json!({ "remoteWrites": true, "lan": null })
    }
}

/// Remote access open on the desktop host with the LAN state read as `on`, Advanced open.
fn page(on: bool) -> Runtime<State> {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(host_config());
    s.about.tunnel.lan.read_status(&lan_status(on));
    let mut rt = runtime_with(s, (1280.0, 2600.0));
    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_remote_access::PAGE));
        s.toggle_disclosure(crate::settings_remote_access::ADVANCED);
        true
    });
    rt.frame(0.016);
    rt.frame(1.0);
    rt
}

#[test]
fn the_lan_state_comes_from_the_status_without_its_token() {
    let mut lan = LanUi::default();
    assert!(!lan.read && !lan.on());
    lan.read_status(&lan_status(true));
    assert!(lan.read && lan.on());
    assert_eq!(lan.url.as_deref(), Some("http://192.168.1.5:8080/"), "the token fragment never shows");
    lan.read_status(&lan_status(false));
    assert!(lan.read && !lan.on());
}

#[test]
fn the_share_read_carries_the_lan_state() {
    let mut s = loaded();
    s.first_run.config = Some(host_config());
    assert!(!s.lan_row_shown(), "hidden until the host's LAN state is known");
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(lan_status(true)));
    assert!(s.about.tunnel.lan.on());
    assert!(s.lan_row_shown());
    // A browser never draws it (React: desktop while remote access runs).
    s.first_run.gate = crate::first_run::Gate::Ok;
    assert!(!s.lan_row_shown());
}

#[test]
fn same_wifi_off_shows_the_off_line_and_turns_on_over_the_host_socket() {
    let mut rt = page(false);
    assert!(present(&rt, "remote-access-lan"));
    assert!(shows(&rt, "Same Wi-Fi"));
    assert!(shows(&rt, "Let devices on this network connect directly."));
    tap(&mut rt, "remote-access-lan-switch");
    let (_, payload) = last_call_of(&rt, WsRequestType::ListenersSetLan).expect("listeners_set_lan sent");
    assert_eq!(payload, json!({ "enabled": true }));
    assert!(rt.state.about.tunnel.lan.saving);

    rt.update_if(|s, _| {
        s.lan_set_replied(Ok(Some(lan_status(true))));
        true
    });
    rt.frame(0.016);
    assert!(!rt.state.about.tunnel.lan.saving);
    assert!(shows(&rt, "Devices on this network can connect at http://192.168.1.5:8080/."));
    assert!(!shows(&rt, "secret"));
}

#[test]
fn same_wifi_on_turns_off_and_a_failure_shows_under_the_row() {
    let mut rt = page(true);
    tap(&mut rt, "remote-access-lan-switch");
    let (_, payload) = last_call_of(&rt, WsRequestType::ListenersSetLan).expect("listeners_set_lan sent");
    assert_eq!(payload, json!({ "enabled": false }));
    rt.update_if(|s, _| {
        s.lan_set_replied(Err(WsError { code: "LISTENERS_FAILED".into(), message: "port in use".into(), details: None }));
        true
    });
    rt.frame(0.016);
    assert!(present(&rt, "remote-access-lan-error"));
    assert!(shows(&rt, "port in use"));
    // Trying again clears it.
    tap(&mut rt, "remote-access-lan-switch");
    assert!(rt.state.about.tunnel.lan.error.is_none());
}
