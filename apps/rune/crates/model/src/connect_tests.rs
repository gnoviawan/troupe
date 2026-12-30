use serde_json::json;
use troupe_protocol::ws::{GithubAccessibleRepo, Route, RouteKind, RouteSource};

use super::*;
use crate::remote::{SavedHostRoute, SavedHosts, SavedRouteSource, plan_route_race, route_endpoint_base};

#[test]
fn copy_labels_and_quota_error_match_react_1_to_1() {
    assert_eq!(plan_summary_label("free", 2, 3), "Free · 2 of 3 computers");
    assert_eq!(plan_summary_label("pro", 5, 15), "Pro · 5 of 15 computers");
    assert_eq!(plan_summary_label("team", 12, 50), "Team · 12 of 50 computers");

    let cloud_host = FleetHostRecord {
        host_id: "h1".into(),
        display_name: "Studio Mac".into(),
        public_spki: "spki-1".into(),
        e2ee_only: false,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 100,
        managed_hostname: Some("h1.connect.usetroupe.dev".into()),
        routes: vec![Route {
            kind: RouteKind::Tunnel,
            url: "https://h1.connect.usetroupe.dev".into(),
            source: RouteSource::Advertised,
        }],
        repos: vec![],
    };
    assert_eq!(human_fleet_status(&cloud_host, false), "Online · Cloud");

    let mut relay_only = cloud_host.clone();
    relay_only.e2ee_only = true;
    assert_eq!(
        human_fleet_status(&relay_only, false),
        "Online · Encrypted relay"
    );

    let mut lan_host = cloud_host.clone();
    lan_host.routes.push(Route {
        kind: RouteKind::Lan,
        url: "http://192.168.1.25:4123".into(),
        source: RouteSource::Advertised,
    });
    assert_eq!(
        human_fleet_status(&lan_host, true),
        "Online · Same Wi-Fi"
    );
    assert_eq!(human_fleet_status(&lan_host, false), "Online · Cloud");

    let mut tailnet_http = cloud_host.clone();
    tailnet_http.routes.push(Route {
        kind: RouteKind::Tailnet,
        url: "http://100.64.0.9:4123".into(),
        source: RouteSource::Advertised,
    });
    assert_eq!(human_fleet_status(&tailnet_http, true), "Online · Tailnet");
    assert_eq!(human_fleet_status(&tailnet_http, false), "Online · Cloud");

    let mut tailnet_https = cloud_host.clone();
    tailnet_https.routes.push(Route {
        kind: RouteKind::Tailnet,
        url: "https://studio.tailnet.ts.net".into(),
        source: RouteSource::Advertised,
    });
    assert_eq!(human_fleet_status(&tailnet_https, false), "Online · Tailnet");

    let mut offline = cloud_host;
    offline.online = false;
    assert_eq!(human_fleet_status(&offline, true), "Offline");

    // The fragment's issuer matches the one remembered before the redirect: accepted.
    let remembered = trusted_oauth_issuer(Some("https://self.example.com/"), None);
    let (parsed, cleaned) = take_connect_session_fragment(
        "#/c/chat-1&connect_session=tok%20123&connect_url=https%3A%2F%2Fself.example.com%2F",
        &remembered,
    );
    assert_eq!(
        parsed,
        ConnectFragment::Session {
            session_token: "tok 123".into(),
            connect_url: "https://self.example.com".into(),
        }
    );
    assert_eq!(cleaned, "#/c/chat-1");

    let details = json!({ "plan": "free", "maxHosts": 3, "activeHosts": 3 });
    let (_, quota) = extract_error_state(
        Some("HOST_LIMIT_EXCEEDED"),
        "Free plan allows up to 3 linked computers",
        Some(&details),
    );
    let quota = quota.expect("quota state");
    assert_eq!(quota.plan, "free");
    assert_eq!(quota.max_hosts, 3);
    assert_eq!(quota.active_hosts, 3);
}

#[test]
fn fleet_syncs_into_saved_hosts_and_orders_tunnel_ahead_of_relay() {
    let mut model = TroupeConnectModel::default();
    let mut saved = SavedHosts::default();

    model.apply_fleet(
        ConnectFleetReply {
            user: ConnectUserSummary {
                github_user_id: 7,
                github_login: "gnoviawan".into(),
                avatar_url: None,
            },
            entitlement: ConnectEntitlement {
                plan: "free".into(),
                max_hosts: 3,
                active_hosts: 1,
            },
            issuer_public_spki: "issuer-spki".into(),
            hosts: vec![FleetHostRecord {
                host_id: "host-studio".into(),
                display_name: "Home Mac Studio".into(),
                public_spki: "host-spki-1".into(),
                e2ee_only: false,
                online: true,
                relay_connected: true,
                last_seen_at_ms: 1_000,
                managed_hostname: Some("host-studio.connect.usetroupe.dev".into()),
                routes: vec![
                    Route {
                        kind: RouteKind::Relay,
                        url: "https://connect.usetroupe.dev".into(),
                        source: RouteSource::Advertised,
                    },
                    Route {
                        kind: RouteKind::Tunnel,
                        url: "https://host-studio.connect.usetroupe.dev".into(),
                        source: RouteSource::Advertised,
                    },
                ],
                repos: vec!["gnoviawan/troupe".into()],
            }],
            pending_requests: vec![],
        },
        &mut saved,
        1_000,
        None,
    );

    let host = saved.get("host-studio", 1_000).expect("saved host");
    assert_eq!(host.display_name, "Home Mac Studio");
    assert_eq!(host.routes.len(), 2);

    let plan = plan_route_race(&host.routes, Some("https:"), None);
    assert_eq!(plan.candidates.len(), 2);
    assert_eq!(plan.candidates[0].route.kind, RouteKind::Tunnel);
    assert_eq!(plan.candidates[1].route.kind, RouteKind::Relay);

    let relay_route = SavedHostRoute {
        url: "https://connect.usetroupe.dev".into(),
        kind: RouteKind::Relay,
        source: SavedRouteSource::Advertised,
        first_seen_at: 1_000,
        last_seen_at: 1_000,
    };
    assert_eq!(
        route_endpoint_base(&relay_route, "host-studio").as_deref(),
        Some("https://connect.usetroupe.dev/v1/relay/host-studio")
    );
}

#[test]
fn merges_connect_and_local_github_repos_and_detects_cloned_paths() {
    let mut model = TroupeConnectModel::default();
    model.merge_github_repos(
        vec![ConnectRemoteRepo {
            full_name: "gnoviawan/troupe".into(),
            owner: "gnoviawan".into(),
            name: "troupe".into(),
            default_branch: "dev".into(),
            is_private: false,
            description: None,
        }],
        &[
            GithubAccessibleRepo {
                full_name: "gnoviawan/troupe".into(),
                owner: "gnoviawan".into(),
                name: "troupe".into(),
                default_branch: "dev".into(),
                is_private: false,
                description: None,
                local_project_id: Some("p1".into()),
                local_path: Some("/Users/dev/Troupe/gnoviawan/troupe".into()),
            },
            GithubAccessibleRepo {
                full_name: "octocat/hello-world".into(),
                owner: "octocat".into(),
                name: "hello-world".into(),
                default_branch: "main".into(),
                is_private: false,
                description: None,
                local_project_id: None,
                local_path: None,
            },
        ],
    );
    assert_eq!(model.github_repos.len(), 2);
    let paths = vec![Some("/Users/dev/Troupe/gnoviawan/troupe".to_owned())];
    assert!(is_repo_registered("gnoviawan/troupe", &paths));
    assert!(!is_repo_registered("octocat/hello-world", &paths));
}

#[test]
fn a_fragment_naming_another_issuer_is_discarded_and_still_stripped() {
    // Nothing remembered and no saved session: only the default issuer is trusted.
    let trusted = trusted_oauth_issuer(None, None);
    assert_eq!(trusted, DEFAULT_CONNECT_URL);
    let (parsed, cleaned) = take_connect_session_fragment(
        "#/c/chat-1&connect_session=tok_evil&connect_url=https%3A%2F%2Fevil.example.com",
        &trusted,
    );
    assert_eq!(
        parsed,
        ConnectFragment::IssuerMismatch {
            fragment_url: "https://evil.example.com".into()
        }
    );
    assert_eq!(cleaned, "#/c/chat-1", "the token never stays in the URL bar");

    // The remembered issuer wins over the saved session's, so a saved session's issuer does
    // not admit a redirect when sign-in started against another server.
    let trusted = trusted_oauth_issuer(Some("https://self.example.com"), Some(DEFAULT_CONNECT_URL));
    let (parsed, _) = take_connect_session_fragment(
        "#connect_session=tok&connect_url=https%3A%2F%2Fconnect.usetroupe.dev",
        &trusted,
    );
    assert!(matches!(parsed, ConnectFragment::IssuerMismatch { .. }));

    // A fragment without `connect_url` signs in to the trusted issuer, never another one.
    let (parsed, cleaned) = take_connect_session_fragment("#connect_session=tok", &trusted);
    assert_eq!(
        parsed,
        ConnectFragment::Session {
            session_token: "tok".into(),
            connect_url: "https://self.example.com".into(),
        }
    );
    assert_eq!(cleaned, "");
}

#[test]
fn an_issuer_change_bumps_the_sign_in_generation() {
    let mut model = TroupeConnectModel::default();
    let start = model.sign_in_generation;
    model.set_connect_url(DEFAULT_CONNECT_URL);
    assert_eq!(model.sign_in_generation, start, "same issuer keeps the generation");
    model.set_connect_url("https://self.example.com");
    assert_eq!(model.sign_in_generation, start + 1);
}

fn fleet_host(host_id: &str) -> FleetHostRecord {
    FleetHostRecord {
        host_id: host_id.into(),
        display_name: host_id.into(),
        public_spki: format!("{host_id}-spki"),
        e2ee_only: true,
        online: true,
        relay_connected: true,
        last_seen_at_ms: 1_000,
        managed_hostname: None,
        routes: vec![],
        repos: vec![],
    }
}

/// #2840: a desktop never saves its own Connect record as a remote host.
#[test]
fn fleet_sync_skips_this_desktop_computer() {
    let model = TroupeConnectModel {
        fleet_hosts: vec![fleet_host("this-pc"), fleet_host("other")],
        ..TroupeConnectModel::default()
    };
    let mut saved = SavedHosts::default();
    model.sync_fleet_into_saved_hosts(&mut saved, 1_000, Some("this-pc"));
    assert!(saved.get("this-pc", 1_000).is_none());
    assert!(saved.get("other", 1_000).is_some());

    let mut browser = SavedHosts::default();
    model.sync_fleet_into_saved_hosts(&mut browser, 1_000, None);
    assert!(browser.get("this-pc", 1_000).is_some());
}

/// #2840: "This computer" uses the same words as "Your computers" for the encrypted relay.
#[test]
fn this_computer_status_matches_the_fleet_vocabulary() {
    assert_eq!(this_computer_status_label(true, true, true), "Online · Encrypted relay");
    assert_eq!(this_computer_status_label(true, true, true), human_fleet_status(&fleet_host("h"), false));
    assert_eq!(this_computer_status_label(true, true, false), "Online · Cloud");
    assert_eq!(this_computer_status_label(true, false, true), "Linked · Connecting");
    assert_eq!(this_computer_status_label(false, false, false), "Not linked");
}
