use super::*;
use crate::tests::loaded;

#[test]
fn quick_default_and_named_payload_preview() {
    let mut t = TunnelUi::default();
    assert_eq!(t.payload(), json!({"mode":"quick"}));
    t.mode = 1;
    t.id = TextEdit::new("tunnel-id");
    t.credentials = TextEdit::new("/host/credentials.json");
    t.hostname = TextEdit::new("troupe.example.com");
    assert_eq!(t.payload(), json!({"mode":"named","tunnelId":"tunnel-id","credentialsFile":"/host/credentials.json","hostname":"troupe.example.com"}));
    assert_eq!(t.preview().as_deref(), Some("https://troupe.example.com"));
}

#[test]
fn policy_and_remote_browser_never_admit_admin_controls() {
    let mut s = loaded();
    for (policy, message) in [(None, ""), (Some("off"), "Turned off by your administrator"), (Some("view-only"), "Limited to view-only by your administrator"), (Some("unrestricted"), "")] {
        s.first_run.remote_policy = policy.map(str::to_owned);
        assert!(!s.tunnel_allowed());
        assert_eq!(s.remote_policy_message(), message);
        s.about.tunnel.url = TextEdit::new("draft");
        s.save_tunnel();
        assert_eq!(s.about.tunnel.url.text, "draft");
        assert!(!s.about.tunnel.busy);
    }
}

#[test]
fn host_rejections_are_exact_and_preserve_draft() {
    let mut s = loaded();
    s.about.tunnel.mode = 2;
    for url in ["http://example.com", "https://user@example.com", "https://example.com?q=1", "https://example.com#fragment"] {
        s.about.tunnel.url = TextEdit::new(url);
        s.tunnel_fetched(AboutFetch::TunnelSave, Err(HttpError::Refused { status: 200, code: "REMOTE_TUNNEL_CONFIG_INVALID".into(), message: "invalid external tunnel URL".into() }));
        assert_eq!(s.about.tunnel.url.text, url);
        assert_eq!(s.about.tunnel.error.as_deref(), Some("invalid external tunnel URL"));
        assert!(!s.about.tunnel.busy);
    }
    s.about.tunnel.url = TextEdit::new("https://troupe.example.com");
    assert_eq!(s.about.tunnel.payload(), json!({"mode":"external", "url":"https://troupe.example.com"}));
}

#[test]
fn a_token_share_reply_builds_no_reusable_link() {
    let mut s = loaded();
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({"tunnelMode":{"mode":"named"}, "tunnel":"https://troupe.example.com#token=secret"})));
    assert!(s.about.qr.is_none());
    assert!(s.about.share.is_none());
    s.first_run.config = Some(client::Config { token: Some("secret".into()), ..host_admin().first_run.config.unwrap() });
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelRunning":true, "tunnelMode":{"mode":"external"}, "tunnel":"https://troupe.example.com"})));
    assert!(s.about.qr.is_none(), "an external address is not turned into a #token= link");
    assert!(s.about.share.is_none());
}

#[test]
fn status_refresh_preserves_failed_draft() {
    let mut s = loaded();
    s.about.tunnel.mode = 2;
    s.about.tunnel.url = TextEdit::new("https://draft.example.com");
    s.about.tunnel.dirty = true;
    s.tunnel_fetched(AboutFetch::TunnelSave, Err(HttpError::Network("down".into())));
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}})));
    assert_eq!(s.about.tunnel.payload(), json!({"mode":"external", "url":"https://draft.example.com"}));
}

#[test]
fn status_read_never_copies_bare_named_url_as_share() {
    let mut s = loaded();
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"named","hostname":"troupe.example.com"}, "tunnel":"https://troupe.example.com"})));
    assert!(s.about.qr.is_none());
    assert_eq!(s.about.tunnel.hostname.text, "troupe.example.com");
}

fn host_admin() -> State {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(client::Config {
        base_url: "http://127.0.0.1:1".into(), token: None,
        device_id: "d".into(), client_instance_id: "i".into(), seed: 0,
        expected_host_id: None,
        host_local: Some(client::HostLocalCredential::new(|| Some("host-proof".into()))),
        device: None,
    });
    s.about.tunnel.credential_available = true;
    s
}

#[test]
fn host_admin_sends_exact_payload_and_share_after_health_race() {
    let mut s = host_admin();
    s.about.tunnel.mode = 1;
    s.about.tunnel.id = TextEdit::new("named-id");
    s.about.tunnel.credentials = TextEdit::new("/host/key.json");
    s.about.tunnel.hostname = TextEdit::new("stable.example.com");
    s.save_tunnel();
    let (tag, request) = s.about.sent.last().unwrap();
    assert_eq!(*tag, AboutFetch::TunnelSave);
    assert_eq!(request.path, "/server/tunnel");
    assert_eq!(request.method, Method::Post);
    assert_eq!(request.body, Some(json!({"mode":"named", "tunnelId":"named-id", "credentialsFile":"/host/key.json", "hostname":"stable.example.com"})));
    s.first_run.remote_policy = None;
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"named"}, "tunnel":"https://stable.example.com"})));
    s.tunnel_fetched(AboutFetch::TunnelHealth, Ok(json!({"remotePolicy":"unrestricted"})));
    let (tag, request) = s.about.sent.last().unwrap();
    assert_eq!(*tag, AboutFetch::TunnelShare);
    assert_eq!(request.path, "/server/tunnel/share");
    assert_eq!(request.method, Method::Post);
    for policy in [None, Some("off"), Some("view-only")] {
        s.first_run.remote_policy = policy.map(str::to_owned);
        assert!(!s.tunnel_allowed());
    }
}

#[test]
fn read_replies_cannot_release_an_in_flight_save() {
    let mut s = host_admin();
    s.save_tunnel();
    assert!(s.about.tunnel.busy);
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}})));
    assert!(s.about.tunnel.busy);
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({})));
    assert!(s.about.tunnel.busy);
    s.tunnel_fetched(AboutFetch::TunnelShare, Err(HttpError::Network("down".into())));
    assert!(s.about.tunnel.busy);
    assert!(!s.about.tunnel.load_failed);
    assert!(s.about.tunnel.error.is_none());
    let sent = s.about.sent.len();
    s.save_tunnel();
    assert_eq!(s.about.sent.len(), sent);
    s.tunnel_fetched(AboutFetch::TunnelSave, Err(HttpError::Network("save failed".into())));
    assert!(!s.about.tunnel.busy);
}

#[test]
fn health_and_status_request_only_one_share_per_load() {
    let mut s = host_admin();
    s.load_tunnel();
    s.tunnel_fetched(AboutFetch::TunnelHealth, Ok(json!({"remotePolicy":"unrestricted"})));
    assert_eq!(s.about.sent.iter().filter(|(tag, _)| *tag == AboutFetch::TunnelShare).count(), 0);
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}})));
    assert_eq!(s.about.sent.iter().filter(|(tag, _)| *tag == AboutFetch::TunnelShare).count(), 1);
}

#[test]
fn tunnel_status_changes_never_build_a_share_link() {
    let mut s = loaded();
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({"tunnel":"https://old.example.com#token=old"})));
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnel":"https://old.example.com"})));
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnel":"https://new.example.com"})));
    assert!(s.about.share.is_none());
    assert!(s.about.qr.is_none());
}

#[test]
fn reopen_during_share_load_keeps_the_request_guard() {
    let mut s = host_admin();
    s.load_tunnel();
    s.tunnel_fetched(AboutFetch::TunnelHealth, Ok(json!({"remotePolicy":"unrestricted"})));
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}})));
    assert!(s.about.tunnel.share_pending);
    assert!(s.about.tunnel.share_requested);
    let sent = s.about.sent.len();
    s.load_tunnel();
    assert_eq!(s.about.sent.len(), sent);
    assert!(s.about.tunnel.share_requested);
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({})));
    s.load_tunnel();
    assert_eq!(s.about.sent.len(), sent + 2);
    assert!(!s.about.tunnel.share_requested);
}

#[test]
fn unsafe_urls_send_no_request() {
    let mut s = host_admin();
    s.about.tunnel.mode = 2;
    for url in ["http://example.com", "https://user@example.com", "https://example.com?q=1", "https://example.com#fragment"] {
        s.about.tunnel.url = TextEdit::new(url);
        let count = s.about.sent.len();
        s.save_tunnel();
        assert_eq!(s.about.sent.len(), count);
        assert_eq!(s.about.tunnel.error.as_deref(), Some("public URL requires HTTPS without userinfo, query or fragment"));
    }
}

#[test]
fn save_invalidates_older_share() {
    let shares = |s: &State| s.about.sent.iter().filter(|(tag, _)| *tag == AboutFetch::TunnelShare).count();
    let mut s = host_admin();
    // A poll's health and status replies send the share read.
    s.load_tunnel();
    s.tunnel_fetched(AboutFetch::TunnelHealth, Ok(json!({"status":"ok", "remotePolicy":"unrestricted"})));
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelRunning":false, "tunnelMode":{"mode":"quick"}})));
    assert_eq!(shares(&s), 1, "the share read is in flight before the save");
    assert!(s.about.tunnel.share_pending);

    s.about.tunnel.mode = 2;
    s.about.tunnel.url = TextEdit::new("https://saved.example.com");
    s.save_tunnel();
    assert!(s.about.tunnel.busy, "the save is sent while the share read is in flight");
    s.tunnel_fetched(AboutFetch::TunnelSave, Ok(json!({"tunnelMode":{"mode":"external"}, "tunnel":"https://saved.example.com"})));

    // The read sent before the save replies late: it is not applied, and a fresh read goes out.
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({"remoteWrites":true})));
    assert!(!s.about.host_allows_writes, "a share read from before the save is not applied");
    assert!(!s.about.tunnel.host_writes_read);
    assert_eq!(shares(&s), 2, "the setting is read again for the saved address");

    // The fresh read's reply applies.
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({"remoteWrites":true})));
    assert!(s.about.host_allows_writes);
    assert!(s.about.tunnel.host_writes_read);
}

#[test]
fn stopped_status_clears_qr() {
    let mut s = loaded();
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({"tunnel":"https://old.example.com#token=old"})));
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelRunning":false,"tunnelMode":{"mode":"quick"}})));
    assert!(s.about.qr.is_none());
    assert!(s.about.share.is_none());
}

#[test]
fn polling_is_serialized_and_stops_when_closed() {
    let mut s = loaded();
    s.poll_tunnel(false);
    assert!(s.about.sent.is_empty());
    s.poll_tunnel(true);
    assert_eq!(s.about.sent.len(), 2);
    s.now = 4.0;
    s.poll_tunnel(true);
    assert_eq!(s.about.sent.len(), 2);
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({})));
    s.now = 2.9;
    s.poll_tunnel(true);
    assert_eq!(s.about.sent.len(), 2);
    s.now = 3.0;
    s.poll_tunnel(true);
    assert_eq!(s.about.sent.len(), 4);
}

#[test]
fn tunnel_tick_requests_runtime_deadline() {
    let mut s = loaded();
    s.settings_ui.page = Some(crate::settings_remote_access::PAGE);
    s.overlays.open(crate::settings_view::APP);
    let mut wakes = Vec::new();
    s.tunnel_tick(|due| wakes.push(due));
    assert_eq!(wakes, vec![3.0]);
    assert_eq!(s.about.sent.len(), 2);
}

#[test]
fn project_settings_after_remote_access_requests_no_poll_or_wake() {
    let mut s = loaded();
    s.settings_ui.page = Some(crate::settings_remote_access::PAGE);
    s.overlays.open(crate::settings_view::APP);
    s.close_settings();
    s.overlays.open(crate::project_settings::PROJECT);
    s.tunnel_tick(|_| panic!("closed App settings must not schedule polling"));
    assert!(s.about.sent.is_empty());
}

#[test]
fn linked_host_on_saved_quick_can_switch_to_the_connect_address() {
    let mut s = host_admin();
    let connect = json!({"available":true, "hostname":"0123456789abcdef.usetroupe.dev", "unavailableReason":null});
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}, "connectTunnel":connect})));
    assert_eq!(s.about.tunnel.mode, 0);
    assert_eq!(s.about.tunnel.web_address_options()[1], ("connection.webAddress.connect", Some(MANAGED)));
    assert_eq!(s.about.tunnel.connect_unavailable, None);
    s.about.tunnel.mode = MANAGED;
    s.about.tunnel.dirty = true;
    assert_eq!(s.about.tunnel.preview().as_deref(), Some("https://0123456789abcdef.usetroupe.dev"));
    s.save_tunnel();
    let (tag, request) = s.about.sent.last().unwrap();
    assert_eq!(*tag, AboutFetch::TunnelSave);
    assert_eq!(request.body, Some(json!({"mode":"managed"})));
    s.tunnel_fetched(AboutFetch::TunnelSave, Ok(json!({"tunnelMode":{"mode":"managed", "hostname":"0123456789abcdef.usetroupe.dev"}})));
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"managed", "hostname":"0123456789abcdef.usetroupe.dev"}, "connectTunnel":connect})));
    assert_eq!(s.about.tunnel.mode, MANAGED);
}

#[test]
fn connect_address_is_hidden_with_the_reason_when_unavailable() {
    let mut s = host_admin();
    for (reason, copy) in [
        ("not-linked", None),
        ("e2ee-only", Some("The Troupe Connect address is off while end-to-end encrypted relay only is on.")),
        ("not-provisioned", Some("Troupe Connect has not assigned this host an address yet.")),
    ] {
        s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}, "connectTunnel":{"available":false, "hostname":null, "unavailableReason":reason}})));
        assert_eq!(s.about.tunnel.web_address_options().len(), 4, "Off, Quick, Named, Own: {reason}");
        assert_eq!(s.about.tunnel.connect_unavailable, copy, "{reason}");
    }
}

#[test]
fn a_saved_connect_address_keeps_its_option_when_the_host_reports_no_hostname() {
    let mut s = host_admin();
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"managed"}})));
    assert_eq!(s.about.tunnel.mode, MANAGED);
    assert_eq!(s.about.tunnel.web_address_options().len(), 5, "the selected option always exists");
    assert_eq!(s.about.tunnel.preview(), None);
}

/// #2840: Web address picks Off until an address runs; Off is not offered while one runs (no
/// host route stops it), and saving a running address restarts only the address.
#[test]
fn web_address_select_offers_off_and_saves_while_running() {
    let mut s = host_admin();
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}, "tunnelRunning": false})));
    assert!(s.about.tunnel.web_address_off());
    assert_eq!(s.about.tunnel.web_address_index(), 0);
    assert_eq!(s.about.tunnel.web_address_options()[0], ("connection.webAddress.off", None));
    // Pick Cloudflare named tunnel, then Off again.
    let named = s.about.tunnel.web_address_options().iter().position(|(_, m)| *m == Some(1)).unwrap();
    s.about.tunnel.pick_web_address(named);
    assert!(s.about.tunnel.dirty && s.about.tunnel.mode == 1);
    assert_eq!(s.about.tunnel.web_address_index(), named);
    s.about.tunnel.pick_web_address(0);
    assert!(s.about.tunnel.web_address_off());

    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}, "tunnelRunning": true, "tunnel": "https://a.trycloudflare.com"})));
    assert!(s.about.tunnel.running);
    assert!(s.about.tunnel.web_address_options().iter().all(|(_, m)| m.is_some()), "no Off while an address runs (web)");
    assert_eq!(s.about.tunnel.web_address_options()[s.about.tunnel.web_address_index()].1, Some(0));
    s.about.tunnel.mode = 2;
    s.about.tunnel.url = TextEdit::new("https://troupe.example.com");
    s.about.tunnel.dirty = true;
    let before = s.about.sent.len();
    s.save_tunnel();
    assert_eq!(s.about.sent.len(), before + 1, "a running address saves (the host restarts it)");
    assert_eq!(s.about.sent.last().unwrap().0, AboutFetch::TunnelSave);
}

#[test]
fn end_to_end_encrypted_only_refuses_a_web_address_save() {
    let mut s = host_admin();
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}, "connectTunnel":{"available":false, "hostname":null, "unavailableReason":"e2ee-only"}})));
    assert!(s.about.tunnel.relay_only);
    s.about.tunnel.dirty = true;
    let before = s.about.sent.len();
    s.save_tunnel();
    assert_eq!(s.about.sent.len(), before, "Off while End-to-end encrypted only is on");
}

#[test]
fn a_saved_end_to_end_encrypted_only_switch_refuses_a_save_while_unlinked() {
    let mut s = host_admin();
    let mut status = crate::settings_troupe_connect_tests::sample_host_status("https://connect.usetroupe.dev");
    status.linked = false;
    status.e2ee_only = true;
    s.troupe_connect.model.host_status = Some(status);
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}, "connectTunnel":{"available":false, "hostname":null, "unavailableReason":"not-linked"}})));
    assert!(!s.about.tunnel.relay_only);
    assert!(s.web_address_blocked());
    s.about.tunnel.dirty = true;
    let before = s.about.sent.len();
    s.save_tunnel();
    assert_eq!(s.about.sent.len(), before);
}

#[test]
fn desktop_off_stops_a_running_address_over_the_host_local_socket() {
    // React shows Off on the desktop while an address runs; saving it stops the address.
    let mut s = host_admin();
    s.about.tunnel.can_turn_off = true;
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"quick"}, "tunnelRunning": true, "tunnel": "https://a.trycloudflare.com"})));
    assert!(s.about.tunnel.running);
    let off = s.about.tunnel.web_address_options().iter().position(|(_, m)| m.is_none()).expect("Off while an address runs");
    s.about.tunnel.pick_web_address(off);
    assert!(s.about.tunnel.off_picked && s.about.tunnel.dirty && s.about.tunnel.web_address_off());
    assert_eq!(s.about.tunnel.web_address_index(), off);

    let before = s.about.sent.len();
    s.save_tunnel();
    assert_eq!(s.about.sent.len(), before, "Off is not a /server/tunnel save");
    let stop = s.session.sync.sent.iter().any(|c| {
        matches!(c, client::ws::Command::Call { kind: troupe_protocol::ws::WsRequestType::ListenersSetTunnel, payload, .. } if *payload == json!({"enabled": false}))
    });
    assert!(stop, "listeners_set_tunnel {{enabled: false}} sent");
    assert!(s.about.tunnel.busy);

    s.tunnel_stopped(Ok(None));
    let t = &s.about.tunnel;
    assert!(!t.running && !t.off_picked && !t.dirty && !t.busy && t.success);

    // Picking another address clears a pending Off.
    s.about.tunnel.running = true;
    s.about.tunnel.pick_web_address(off);
    let quick = s.about.tunnel.web_address_options().iter().position(|(_, m)| *m == Some(0)).unwrap();
    s.about.tunnel.pick_web_address(quick);
    assert!(!s.about.tunnel.off_picked);
}
