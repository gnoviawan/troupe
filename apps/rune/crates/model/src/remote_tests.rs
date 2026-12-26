use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource};

use super::*;

fn host() -> AuthHost {
    AuthHost {
        id: "host-1".into(),
        display_name: "Home box".into(),
        public_spki: "spki-1".into(),
        generation: 1,
    }
}

fn route(url: &str, kind: RouteKind) -> Route {
    Route {
        url: url.into(),
        kind,
        source: RouteSource::Advertised,
    }
}

fn saved(url: &str, kind: RouteKind) -> SavedHostRoute {
    SavedHostRoute {
        url: url.into(),
        kind,
        source: SavedRouteSource::Advertised,
        first_seen_at: 1,
        last_seen_at: 1,
    }
}

#[test]
fn normalizes_route_base_urls_literally() {
    assert_eq!(normalize_route_url("HTTP://EXAMPLE.COM:80/path?q=1#frag").as_deref(), Some("http://example.com"));
    assert_eq!(normalize_route_url("https://EXAMPLE.COM:443/lan").as_deref(), Some("https://example.com"));
    assert_eq!(normalize_route_url("ws://192.168.1.20:8080/ws").as_deref(), Some("http://192.168.1.20:8080"));
    assert_eq!(normalize_route_url("wss://host.example.com:444/ws").as_deref(), Some("https://host.example.com:444"));
    assert_eq!(normalize_route_url("https://user:secret@example.com"), None);
    assert_eq!(normalize_route_url("not a url"), None);
}

#[test]
fn persists_hosts_keyed_by_host_id_and_refreshes_identity_fields() {
    let mut store = SavedHosts::default();
    store.upsert_host(&host(), &[route("http://192.168.1.20:8080", RouteKind::Lan)], 1_000).unwrap();
    let renamed = AuthHost {
        display_name: "Renamed".into(),
        ..host()
    };
    store.upsert_host(&renamed, &[], 2_000).unwrap();

    assert_eq!(store.hosts().len(), 1);
    let saved = store.get("host-1", 2_000).unwrap();
    assert_eq!(saved.display_name, "Renamed");
    assert_eq!(saved.public_spki, "spki-1");
    assert!(!saved.archived);
    assert_eq!(saved.routes.len(), 1);
}

#[test]
fn a_changed_host_key_is_refused_instead_of_repinned() {
    let mut store = SavedHosts::default();
    store.upsert_host(&host(), &[], 1).unwrap();
    let changed = AuthHost { public_spki: "other".into(), ..host() };

    assert_eq!(
        store.upsert_host(&changed, &[], 2),
        Err(HostKeyChanged { host_id: "host-1".into() })
    );
    assert_eq!(store.get("host-1", 2).unwrap().public_spki, "spki-1");
    assert_eq!(HostKeyChanged { host_id: "host-1".into() }.to_string(), "Pinned key changed for host host-1; reset and pair again");
}

#[test]
fn merges_advertised_routes_keeps_manual_and_expires_after_seven_days() {
    let mut store = SavedHosts::default();
    store.upsert_host(
        &host(),
        &[
            route("http://192.168.1.20:8080", RouteKind::Lan),
            route("https://tunnel.example.com", RouteKind::Tunnel),
        ],
        10_000,
    )
    .unwrap();
    store.add_manual_route("host-1", "https://custom.example.com:8443", RouteKind::Custom, 11_000);

    let merged = store
        .merge_routes("host-1", &[route("HTTP://192.168.1.20:8080/path", RouteKind::Lan)], 20_000)
        .unwrap();
    assert_eq!(
        merged.routes.iter().map(|r| r.url.as_str()).collect::<Vec<_>>(),
        vec![
            "http://192.168.1.20:8080",
            "https://tunnel.example.com",
            "https://custom.example.com:8443"
        ]
    );
    assert_eq!(
        merged.routes.iter().find(|r| r.url == "http://192.168.1.20:8080").unwrap().last_seen_at,
        20_000
    );

    let unchanged = store.merge_routes("host-1", &[], 20_000 + ADVERTISED_ROUTE_TTL_MS).unwrap();
    assert_eq!(
        unchanged.routes.iter().map(|r| format!("{:?}:{}", r.source, r.url)).collect::<Vec<_>>(),
        vec![
            "Advertised:http://192.168.1.20:8080",
            "Manual:https://custom.example.com:8443"
        ]
    );
    let expired = store.merge_routes("host-1", &[], 20_000 + ADVERTISED_ROUTE_TTL_MS + 1).unwrap();
    assert_eq!(
        expired.routes.iter().map(|r| format!("{:?}:{}", r.source, r.url)).collect::<Vec<_>>(),
        vec!["Manual:https://custom.example.com:8443"]
    );
}

#[test]
fn deduplicates_normalized_advertised_urls_and_refreshes_last_seen_in_place() {
    let existing = vec![saved("http://192.168.1.20:8080", RouteKind::Lan)];
    let merged = merge_advertised_routes(
        &existing,
        &[
            route("http://192.168.1.20:8080/", RouteKind::Lan),
            route("ws://192.168.1.20:8080/ws", RouteKind::Lan),
        ],
        50,
    );
    assert_eq!(
        merged,
        vec![SavedHostRoute {
            url: "http://192.168.1.20:8080".into(),
            kind: RouteKind::Lan,
            source: SavedRouteSource::Advertised,
            first_seen_at: 1,
            last_seen_at: 50,
        }]
    );
}

#[test]
fn keeps_at_most_16_network_hints_and_prefers_the_newest_success() {
    let mut store = SavedHosts::default();
    store.upsert_host(&host(), &[], 1).unwrap();
    for index in 0..NETWORK_HINT_LIMIT + 2 {
        store.record_route_success("host-1", &format!("http://192.168.1.{index}:8080"), 7, 100 + index as u64);
    }

    let saved = store.get("host-1", 118).unwrap();
    assert_eq!(saved.network_hints.len(), 16);
    assert_eq!(
        saved.network_hints[0],
        RouteNetworkHint {
            epoch: 7,
            route_url: "http://192.168.1.17:8080".into(),
            last_success_at: 117,
        }
    );
    assert!(!saved.network_hints.iter().any(|hint| hint.route_url == "http://192.168.1.0:8080"));
}

#[test]
fn starts_tunnel_250ms_after_lan_and_cancels_the_loser_when_lan_wins() {
    let lan = saved("http://192.168.1.20:8080", RouteKind::Lan);
    let tunnel = saved("https://tunnel.example.com", RouteKind::Tunnel);
    let (mut racer, fx) = RouteRacer::start("host-1", &[lan.clone(), tunnel.clone()], None, None, 0);
    assert_eq!(
        fx,
        vec![
            RaceEffect::WakeAt(ROUTE_FALLBACK_DELAY_MS),
            RaceEffect::StartProbe { route: lan.clone(), deadline: ROUTE_PROBE_TIMEOUT_MS },
        ]
    );

    let fx = racer.step(RaceEvent::Tick { now: ROUTE_FALLBACK_DELAY_MS - 1 });
    assert_eq!(fx, vec![]);
    let fx = racer.step(RaceEvent::Tick { now: ROUTE_FALLBACK_DELAY_MS });
    assert_eq!(
        fx,
        vec![RaceEffect::StartProbe {
            route: tunnel.clone(),
            deadline: ROUTE_FALLBACK_DELAY_MS + ROUTE_PROBE_TIMEOUT_MS,
        }]
    );

    let fx = racer.step(RaceEvent::ProbeSucceeded {
        url: lan.url.clone(),
        now: 300,
        host_id: "host-1".into(),
    });
    assert_eq!(
        fx,
        vec![
            RaceEffect::CancelProbe { url: tunnel.url.clone() },
            RaceEffect::Won { route: lan },
        ]
    );
}

#[test]
fn fallback_starts_at_exactly_250ms_with_three_stalled_direct_routes() {
    let mut routes: Vec<_> = (1..=3).map(|i| saved(&format!("http://192.168.1.{i}:8080"), RouteKind::Lan)).collect();
    let tunnel = saved("https://tunnel.example.com", RouteKind::Tunnel);
    routes.push(tunnel.clone());
    let (mut racer, fx) = RouteRacer::start("host-1", &routes, None, None, 0);
    assert_eq!(fx.iter().filter(|e| matches!(e, RaceEffect::StartProbe { .. })).count(), 2);
    assert!(racer.step(RaceEvent::Tick { now: 249 }).is_empty());
    assert_eq!(racer.step(RaceEvent::Tick { now: 250 }), vec![RaceEffect::StartProbe { route: tunnel, deadline: 3250 }]);
}

#[test]
fn an_unanswered_probe_times_out_after_3000ms_and_the_next_route_starts() {
    let first = saved("http://192.168.1.20:8080", RouteKind::Lan);
    let second = saved("http://192.168.1.21:8080", RouteKind::Lan);
    let (mut racer, fx) = RouteRacer::start_with_limits(
        "host-1",
        &[first.clone(), second.clone()],
        None,
        None,
        0,
        1,
        ROUTE_FALLBACK_DELAY_MS,
        ROUTE_PROBE_TIMEOUT_MS,
    );
    assert_eq!(
        fx,
        vec![RaceEffect::StartProbe { route: first.clone(), deadline: ROUTE_PROBE_TIMEOUT_MS }]
    );
    assert_eq!(ROUTE_PROBE_TIMEOUT_MS, 3_000);

    assert_eq!(racer.step(RaceEvent::Tick { now: 2_999 }), vec![]);
    assert_eq!(
        racer.step(RaceEvent::Tick { now: 3_000 }),
        vec![RaceEffect::StartProbe { route: second, deadline: 6_000 }]
    );
}

#[test]
fn a_route_reporting_a_different_host_never_wins() {
    let wrong = saved("http://192.168.1.21:8080", RouteKind::Lan);
    let right = saved("https://tunnel.example.com", RouteKind::Tunnel);
    let (mut racer, _) = RouteRacer::start("host-1", &[wrong.clone(), right.clone()], None, None, 0);
    racer.step(RaceEvent::Tick { now: ROUTE_FALLBACK_DELAY_MS });

    let fx = racer.step(RaceEvent::ProbeSucceeded {
        url: wrong.url.clone(),
        now: 100,
        host_id: "host-2".into(),
    });
    assert_eq!(fx, vec![]);
    assert!(!racer.is_settled());
    let fx = racer.step(RaceEvent::ProbeSucceeded {
        url: right.url.clone(),
        now: 150,
        host_id: "host-1".into(),
    });
    assert_eq!(fx, vec![RaceEffect::Won { route: right }]);
}

#[test]
fn drops_ws_routes_on_an_https_page_with_the_exact_reason() {
    let lan = saved("ws://192.168.1.20:8080/ws", RouteKind::Lan);
    let tunnel = saved("wss://tunnel.example.com/ws", RouteKind::Tunnel);
    let plan = plan_route_race(&[lan.clone(), tunnel], Some("https:"), None);

    assert_eq!(
        plan.candidates.iter().map(|candidate| candidate.route.url.as_str()).collect::<Vec<_>>(),
        vec!["https://tunnel.example.com"]
    );
    assert_eq!(
        plan.blocked,
        vec![BlockedRoute {
            route: SavedHostRoute { url: "http://192.168.1.20:8080".into(), ..lan },
            reason: "LAN requires a secure address from this page".into(),
        }]
    );
    assert_eq!(MIXED_CONTENT_ROUTE_REASON, "LAN requires a secure address from this page");
}

#[test]
fn bounds_concurrent_probes_at_three_per_host() {
    let routes: Vec<_> = (1..=4)
        .map(|index| saved(&format!("http://192.168.1.{index}:8080"), RouteKind::Lan))
        .collect();
    let (_, fx) = RouteRacer::start("host-1", &routes, None, None, 0);
    let starts = fx.iter().filter(|effect| matches!(effect, RaceEffect::StartProbe { .. })).count();
    assert_eq!(starts, ROUTE_MAX_CONCURRENT_PROBES);
    assert_eq!(ROUTE_MAX_CONCURRENT_PROBES, 3);
}

#[test]
fn requires_10s_standby_lan_health_and_30s_dwell_before_replacing_a_tunnel() {
    let mut policy = RouteSwitchPolicy::default();
    let tunnel = saved("https://tunnel.example.com", RouteKind::Tunnel);
    let lan = saved("http://192.168.1.20:8080", RouteKind::Lan);
    policy.note_voluntary_switch(0);
    policy.note_healthy(&lan.url, 1_000);

    assert!(!policy.should_switch(&tunnel, &lan, false, 10_999));
    assert!(!policy.should_switch(&tunnel, &lan, false, 11_000));
    assert_eq!(ROUTE_STANDBY_HEALTH_MS, 10_000);
    assert_eq!(ROUTE_VOLUNTARY_SWITCH_DWELL_MS, 30_000);
    assert!(policy.should_switch(&tunnel, &lan, false, 30_000));
}

#[test]
fn standby_health_alone_allows_switching_after_10s_without_a_prior_switch() {
    let mut policy = RouteSwitchPolicy::default();
    let tunnel = saved("https://tunnel.example.com", RouteKind::Tunnel);
    let lan = saved("http://192.168.1.20:8080", RouteKind::Lan);
    policy.note_healthy(&lan.url, 1_000);

    assert!(!policy.should_switch(&tunnel, &lan, false, 10_999));
    assert!(policy.should_switch(&tunnel, &lan, false, 11_000));
}

#[test]
fn failure_bypasses_the_dwell() {
    let mut policy = RouteSwitchPolicy::default();
    let tunnel = saved("https://tunnel.example.com", RouteKind::Tunnel);
    let lan = saved("http://192.168.1.20:8080", RouteKind::Lan);
    policy.note_voluntary_switch(0);
    policy.note_healthy(&lan.url, 2_000);

    assert!(policy.should_switch(&tunnel, &lan, true, 2_001));
}

#[test]
fn rename_host_persists_across_reconnect_and_remove_leaves_other_host_untouched() {
    let mut store = SavedHosts::default();
    let alpha = AuthHost {
        id: "host-alpha".into(),
        display_name: "Home Studio".into(),
        public_spki: "spki-alpha".into(),
        generation: 1,
    };
    let beta = AuthHost {
        id: "host-beta".into(),
        display_name: "Cloud Box".into(),
        public_spki: "spki-beta".into(),
        generation: 1,
    };
    store.upsert_host(&alpha, &[route("https://alpha.example.com", RouteKind::Tunnel)], 1_000).unwrap();
    store.upsert_host(&beta, &[route("https://beta.example.com", RouteKind::Tunnel)], 2_000).unwrap();

    let renamed = store.rename_host("host-alpha", "  Studio Mac  ", 3_000).expect("renamed");
    assert_eq!(renamed.display_name, "Studio Mac");
    assert!(renamed.custom_display_name);
    assert!(store.rename_host("host-alpha", "   ", 3_000).is_none());

    let after_reconnect = store
        .upsert_host(&alpha, &[route("https://alpha.example.com", RouteKind::Tunnel)], 4_000)
        .unwrap();
    assert_eq!(after_reconnect.display_name, "Studio Mac");
    assert_eq!(saved_host_last_seen_at(&after_reconnect), Some(4_000));

    assert!(store.remove_host("host-alpha"));
    assert!(store.get("host-alpha", 4_000).is_none());
    let beta_saved = store.get("host-beta", 4_000).expect("beta untouched");
    assert_eq!(beta_saved.display_name, "Cloud Box");
}

#[test]
fn the_planned_endpoint_is_where_the_race_starts() {
    let mut store = SavedHosts::default();
    store
        .upsert_host(
            &host(),
            &[
                route("https://connect.example.com", RouteKind::Relay),
                route("https://tunnel.example.com", RouteKind::Tunnel),
            ],
            1,
        )
        .unwrap();
    let saved = store.get("host-1", 1).unwrap();
    assert_eq!(planned_endpoint(&saved, None, 7).as_deref(), Some("https://tunnel.example.com"), "the relay comes last");

    let on_relay = store.record_route_success("host-1", "https://connect.example.com/v1/relay/host-1", 7, 2).unwrap();
    assert_eq!(
        planned_endpoint(&on_relay, None, 7).as_deref(),
        Some("https://connect.example.com/v1/relay/host-1"),
        "the route that worked last on this network comes first"
    );
    assert_eq!(planned_endpoint(&on_relay, None, 8).as_deref(), Some("https://tunnel.example.com"), "on another network it does not");
}

#[test]
fn the_planned_endpoint_of_a_relay_only_host_names_the_host_and_of_none_is_none() {
    let mut store = SavedHosts::default();
    let bare = store.upsert_host(&host(), &[], 1).unwrap();
    assert_eq!(planned_endpoint(&bare, None, 7), None);

    let relay_only = store.upsert_host(&host(), &[route("https://connect.example.com", RouteKind::Relay)], 1).unwrap();
    assert_eq!(planned_endpoint(&relay_only, None, 7).as_deref(), Some("https://connect.example.com/v1/relay/host-1"));
}

#[test]
fn the_planned_endpoint_falls_back_to_the_first_route_when_the_page_blocks_all() {
    let mut store = SavedHosts::default();
    let lan_only = store.upsert_host(&host(), &[route("http://192.168.1.20:8080", RouteKind::Lan)], 1).unwrap();
    assert_eq!(planned_endpoint(&lan_only, Some("https:"), 7).as_deref(), Some("http://192.168.1.20:8080"));
}
