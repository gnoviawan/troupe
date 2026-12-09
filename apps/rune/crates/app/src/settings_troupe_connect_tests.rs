use model::connect::{
    ConnectEntitlement, ConnectSession, ConnectUserSummary, FleetHostRecord,
    PendingHeadlessHostRequest, QuotaExceededState,
};
use troupe_protocol::ws::{ConnectLinkStatus, Route, RouteKind, RouteSource};

use crate::settings_troupe_connect::ConnectFetch;
use crate::tests::{loaded, present, runtime_with, tap};

fn redraw(rt: &mut rune::Runtime<crate::State>) {
    rt.update_if(|_, _| true);
    rt.frame(0.016);
    rt.frame(1.0);
}

fn joined_words(rt: &rune::Runtime<crate::State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn rune_troupe_connect_settings_opens_from_rail_and_toggles_advanced() {
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-connect");

    assert_eq!(rt.state.troupe_connect.sent.len(), 2);
    assert_eq!(rt.state.troupe_connect.sent[0].0, ConnectFetch::HostStatus);
    assert_eq!(
        rt.state.troupe_connect.sent[1].0,
        ConnectFetch::HostGithubRepos
    );

    rt.state.troupe_connect.model.host_status = Some(ConnectLinkStatus {
        linked: false,
        connect_url: "https://connect.usetroupe.dev".into(),
        host_id: "host-local".into(),
        display_name: "Studio Mac".into(),
        github_user_id: None,
        github_login: None,
        e2ee_only: false,
        relay_connected: false,
        managed_hostname: None,
        workspace_root: "/Users/dev/Troupe".into(),
        plan: None,
        max_hosts: None,
        active_hosts: None,
        last_error: None,
    });
    redraw(&mut rt);

    let initial = joined_words(&rt);
    assert!(initial.contains("Sign in to Troupe Connect"));
    assert!(initial.contains("Sign in with GitHub"));
    assert!(present(&rt, "troupe-connect-signin"));
    assert!(!initial.contains("End-to-end encrypted relay only"));

    tap(&mut rt, "troupe-connect-advanced-toggle");
    redraw(&mut rt);
    let expanded = joined_words(&rt);
    assert!(expanded.contains("End-to-end encrypted relay only"));
    assert!(expanded.contains("Downloaded repositories folder"));
    assert!(present(&rt, "setting-troupe-connect-e2ee-only"));
}

#[test]
fn rune_troupe_connect_settings_renders_fleet_pending_code_and_quota_notice() {
    let mut rt = runtime_with(loaded(), (1280.0, 1400.0));
    tap(&mut rt, "rail-settings");
    tap(&mut rt, "page-troupe-connect");

    rt.state.troupe_connect.model.session = Some(ConnectSession {
        connect_url: "https://connect.usetroupe.dev".into(),
        session_token: "tok_1".into(),
        issuer_public_spki: "spki".into(),
        user: Some(ConnectUserSummary {
            github_user_id: 1,
            github_login: "gnoviawan".into(),
            avatar_url: None,
        }),
    });
    rt.state.troupe_connect.model.entitlement = Some(ConnectEntitlement {
        plan: "free".into(),
        max_hosts: 3,
        active_hosts: 3,
    });
    rt.state.troupe_connect.model.fleet_hosts = vec![FleetHostRecord {
        host_id: "host-vps".into(),
        display_name: "Cloud Ubuntu VPS".into(),
        public_spki: "spki-2".into(),
        e2ee_only: true,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 100,
        managed_hostname: None,
        routes: vec![Route {
            kind: RouteKind::Relay,
            url: "https://connect.usetroupe.dev".into(),
            source: RouteSource::Advertised,
        }],
        repos: vec![],
    }];
    rt.state.troupe_connect.model.pending_requests = vec![PendingHeadlessHostRequest {
        request_id: "req_1".into(),
        code: "482910".into(),
        host_id: "host-mini".into(),
        display_name: "Office Mac Mini".into(),
        created_at_ms: 10,
        expires_at_ms: 99_999,
    }];
    rt.state.troupe_connect.model.quota_exceeded = Some(QuotaExceededState {
        plan: "free".into(),
        max_hosts: 3,
        active_hosts: 3,
        message: "Free plan allows up to 3 linked computers".into(),
    });
    redraw(&mut rt);

    let rendered = joined_words(&rt);
    assert!(rendered.contains("Free · 3 of 3 computers"));
    assert!(rendered.contains("@gnoviawan"));
    assert!(rendered.contains("Online · Encrypted relay"));
    assert!(rendered.contains("Office Mac Mini"));
    assert!(rendered.contains("Computer limit reached (3 of 3)"));
}
