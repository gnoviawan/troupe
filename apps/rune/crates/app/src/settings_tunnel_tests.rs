use super::*;
use crate::tests::loaded;

#[test]
fn quick_default_and_named_payload_preview() {
    let mut t = TunnelUi::default();
    assert_eq!(t.payload(), json!({"mode":"quick"}));
    assert_eq!(
        t.warning(),
        "This address changes every time the tunnel restarts"
    );
    t.mode = 1;
    t.id = TextEdit::new("tunnel-id");
    t.credentials = TextEdit::new("/host/credentials.json");
    t.hostname = TextEdit::new("troupe.example.com");
    assert_eq!(
        t.payload(),
        json!({"mode":"named","tunnelId":"tunnel-id","credentialsFile":"/host/credentials.json","hostname":"troupe.example.com"})
    );
    assert_eq!(t.preview().as_deref(), Some("https://troupe.example.com"));
    assert_eq!(t.warning(), "This address stays the same across restarts");
}

#[test]
fn policy_and_remote_browser_never_admit_admin_controls() {
    let mut s = loaded();
    for (policy, message) in [
        (None, ""),
        (Some("off"), "Turned off by your administrator"),
        (
            Some("view-only"),
            "Limited to view-only by your administrator",
        ),
        (Some("unrestricted"), ""),
    ] {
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
    for url in [
        "http://example.com",
        "https://user@example.com",
        "https://example.com?q=1",
        "https://example.com#fragment",
    ] {
        s.about.tunnel.url = TextEdit::new(url);
        s.tunnel_fetched(
            AboutFetch::TunnelSave,
            Err(HttpError::Refused {
                status: 200,
                code: "REMOTE_TUNNEL_CONFIG_INVALID".into(),
                message: "invalid external tunnel URL".into(),
            }),
        );
        assert_eq!(s.about.tunnel.url.text, url);
        assert_eq!(
            s.about.tunnel.error.as_deref(),
            Some("invalid external tunnel URL")
        );
        assert!(!s.about.tunnel.busy);
    }
    s.about.tunnel.url = TextEdit::new("https://troupe.example.com");
    assert_eq!(
        s.about.tunnel.payload(),
        json!({"mode":"external", "url":"https://troupe.example.com"})
    );
}

#[test]
fn stable_share_reply_drives_qr_and_link() {
    let mut s = loaded();
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({"tunnelMode":{"mode":"named"}, "tunnel":"https://troupe.example.com#token=secret"})));
    assert!(s.about.qr.is_some());
    match s.about.share.as_ref().unwrap() {
        model::setup::share::Share::Ready {
            share_url,
            display_origin,
            has_token,
        } => {
            assert_eq!(share_url, "https://troupe.example.com#token=secret");
            assert_eq!(display_origin, "https://troupe.example.com");
            assert!(*has_token);
        }
        _ => panic!("expected stable share"),
    }
}

#[test]
fn status_refresh_preserves_failed_draft() {
    let mut s = loaded();
    s.about.tunnel.mode = 2;
    s.about.tunnel.url = TextEdit::new("https://draft.example.com");
    s.about.tunnel.dirty = true;
    s.tunnel_fetched(
        AboutFetch::TunnelSave,
        Err(HttpError::Network("down".into())),
    );
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnelMode":{"mode":"quick"}})),
    );
    assert_eq!(
        s.about.tunnel.payload(),
        json!({"mode":"external", "url":"https://draft.example.com"})
    );
}

#[test]
fn status_read_never_copies_bare_named_url_as_share() {
    let mut s = loaded();
    s.tunnel_fetched(AboutFetch::TunnelStatus, Ok(json!({"tunnelMode":{"mode":"named","hostname":"troupe.example.com"}, "tunnel":"https://troupe.example.com"})));
    assert!(s.about.tunnel.stable_share.is_none());
    assert!(s.about.qr.is_none());
    assert_eq!(s.about.tunnel.hostname.text, "troupe.example.com");
}

fn host_admin() -> State {
    let mut s = loaded();
    s.first_run.remote_policy = Some("unrestricted".into());
    s.first_run.config = Some(client::Config {
        base_url: "http://127.0.0.1:1".into(),
        token: None,
        device_id: "d".into(),
        client_instance_id: "i".into(),
        seed: 0,
        host_local: Some(client::HostLocalCredential::new(|| {
            Some("host-proof".into())
        })),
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
    assert_eq!(
        request.body,
        Some(
            json!({"mode":"named", "tunnelId":"named-id", "credentialsFile":"/host/key.json", "hostname":"stable.example.com"})
        )
    );
    s.first_run.remote_policy = None;
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnelMode":{"mode":"named"}, "tunnel":"https://stable.example.com"})),
    );
    s.tunnel_fetched(
        AboutFetch::TunnelHealth,
        Ok(json!({"remotePolicy":"unrestricted"})),
    );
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
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnelMode":{"mode":"quick"}})),
    );
    assert!(s.about.tunnel.busy);
    s.tunnel_fetched(AboutFetch::TunnelShare, Ok(json!({})));
    assert!(s.about.tunnel.busy);
    s.tunnel_fetched(
        AboutFetch::TunnelShare,
        Err(HttpError::Network("down".into())),
    );
    assert!(s.about.tunnel.busy);
    assert!(!s.about.tunnel.load_failed);
    assert!(s.about.tunnel.error.is_none());
    let sent = s.about.sent.len();
    s.save_tunnel();
    assert_eq!(s.about.sent.len(), sent);
    s.tunnel_fetched(
        AboutFetch::TunnelSave,
        Err(HttpError::Network("save failed".into())),
    );
    assert!(!s.about.tunnel.busy);
}

#[test]
fn health_and_status_request_only_one_share_per_load() {
    let mut s = host_admin();
    s.load_tunnel();
    s.tunnel_fetched(
        AboutFetch::TunnelHealth,
        Ok(json!({"remotePolicy":"unrestricted"})),
    );
    assert_eq!(
        s.about
            .sent
            .iter()
            .filter(|(tag, _)| *tag == AboutFetch::TunnelShare)
            .count(),
        0
    );
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnelMode":{"mode":"quick"}})),
    );
    assert_eq!(
        s.about
            .sent
            .iter()
            .filter(|(tag, _)| *tag == AboutFetch::TunnelShare)
            .count(),
        1
    );
}

#[test]
fn changed_bare_status_clears_stale_share_but_same_url_preserves_it() {
    let mut s = loaded();
    s.tunnel_fetched(
        AboutFetch::TunnelShare,
        Ok(json!({"tunnel":"https://old.example.com#token=old"})),
    );
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnel":"https://old.example.com"})),
    );
    assert!(s.about.tunnel.stable_share.is_none());
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnel":"https://new.example.com"})),
    );
    assert!(s.about.tunnel.stable_share.is_none());
    assert!(s.about.share.is_none());
    assert!(s.about.qr.is_none());
}

#[test]
fn reopen_during_share_load_keeps_the_request_guard() {
    let mut s = host_admin();
    s.load_tunnel();
    s.tunnel_fetched(
        AboutFetch::TunnelHealth,
        Ok(json!({"remotePolicy":"unrestricted"})),
    );
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnelMode":{"mode":"quick"}})),
    );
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
    for url in [
        "http://example.com",
        "https://user@example.com",
        "https://example.com?q=1",
        "https://example.com#fragment",
    ] {
        s.about.tunnel.url = TextEdit::new(url);
        let count = s.about.sent.len();
        s.save_tunnel();
        assert_eq!(s.about.sent.len(), count);
        assert_eq!(
            s.about.tunnel.error.as_deref(),
            Some("public URL requires HTTPS without userinfo, query or fragment")
        );
    }
}

#[test]
fn save_invalidates_older_share() {
    let mut s = host_admin();
    s.request_tunnel_share();
    s.about.tunnel.mode = 2;
    s.about.tunnel.url = TextEdit::new("https://saved.example.com");
    s.save_tunnel();
    s.tunnel_fetched(
        AboutFetch::TunnelSave,
        Ok(json!({"tunnelMode":{"mode":"external"}, "tunnel":"https://saved.example.com"})),
    );
    s.tunnel_fetched(
        AboutFetch::TunnelShare,
        Ok(json!({"tunnel":"https://old.example.com#token=old"})),
    );
    assert_eq!(
        s.about.tunnel.stable_share.as_deref(),
        Some("https://saved.example.com")
    );
}

#[test]
fn stopped_status_clears_qr() {
    let mut s = loaded();
    s.tunnel_fetched(
        AboutFetch::TunnelShare,
        Ok(json!({"tunnel":"https://old.example.com#token=old"})),
    );
    s.tunnel_fetched(
        AboutFetch::TunnelStatus,
        Ok(json!({"tunnelRunning":false,"tunnelMode":{"mode":"quick"}})),
    );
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
    s.settings_ui.page = Some("about");
    s.overlays.open(crate::settings_view::APP);
    let mut wakes = Vec::new();
    s.tunnel_tick(|due| wakes.push(due));
    assert_eq!(wakes, vec![3.0]);
    assert_eq!(s.about.sent.len(), 2);
}

#[test]
fn project_settings_after_about_requests_no_poll_or_wake() {
    let mut s = loaded();
    s.settings_ui.page = Some("about");
    s.overlays.open(crate::settings_view::APP);
    s.close_settings();
    s.overlays.open(crate::project_settings::PROJECT);
    s.tunnel_tick(|_| panic!("closed App settings must not schedule polling"));
    assert!(s.about.sent.is_empty());
}
