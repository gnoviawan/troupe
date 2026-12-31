static STORE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(not(target_arch = "wasm32"))]
mod native_store {
    use model::remote::SavedHosts;
    use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource};

    use super::super::store;

    fn identity() -> AuthHost {
        AuthHost {
            id: "host-1".into(),
            display_name: "Host One".into(),
            public_spki: "spki-1".into(),
            generation: 1,
        }
    }

    #[test]
    fn the_native_file_is_owner_only_and_round_trips_public_host_data() {
        let _guard = super::STORE_TEST_LOCK.lock().unwrap();
        let root = std::env::temp_dir().join(format!("troupe-r5-store-{}", std::process::id()));
        let file = root.join("remote").join("client.json");
        store::override_file(Some(file.clone()));
        let mut hosts = SavedHosts::default();
        hosts
            .upsert_host(
                &identity(),
                &[Route { url: "http://192.168.1.20:8080".into(), kind: RouteKind::Lan, source: RouteSource::Advertised }],
                1_000,
            )
            .expect("host pins");
        store::save(&hosts);
        assert_eq!(store::load(), hosts);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(file.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        store::override_file(None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_save_on_another_thread_does_not_replace_this_threads_client_file() {
        let _guard = super::STORE_TEST_LOCK.lock().unwrap();
        let root = std::env::temp_dir().join(format!("troupe-r5-thread-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("client.json");
        std::fs::write(&file, b"{}").unwrap();
        store::override_file(Some(file.clone()));
        let joined = std::thread::spawn(|| {
            let mut state = crate::State::default();
            state.session.server = "http://127.0.0.1:8190".into();
            state.remote_authenticated(&client::ws::AuthenticatedReply {
                host: Some(super::auth_host()),
                routes: Some(vec![super::lan()]),
                ..Default::default()
            });
        })
        .join();
        let bytes = std::fs::read(&file);
        store::override_file(None);
        let _ = std::fs::remove_dir_all(&root);
        joined.expect("the other thread finishes");
        assert_eq!(bytes.expect("client file remains"), b"{}");
    }
}

use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource, WsEvent, WsEventType};

use crate::State;

fn auth_host() -> AuthHost {
    AuthHost {
        id: "host-1".into(),
        display_name: "Host One".into(),
        public_spki: "spki-1".into(),
        generation: 1,
    }
}

fn lan() -> Route {
    Route {
        url: "http://192.168.1.20:8080".into(),
        kind: RouteKind::Lan,
        source: RouteSource::Advertised,
    }
}

#[test]
fn an_authenticated_reply_pins_the_host_and_routes_changed_only_updates_that_host() {
    let mut state = State::default();
    state.session.server = "http://127.0.0.1:8190".into();
    state.remote_authenticated(&client::ws::AuthenticatedReply {
        host: Some(auth_host()),
        routes: Some(vec![lan()]),
        ..Default::default()
    });

    let now = crate::ids::now_ms() as u64;
    let saved = state.remote_hosts.get("host-1", now).expect("host saved");
    assert_eq!(saved.public_spki, "spki-1");
    assert_eq!(saved.routes.iter().map(|route| route.url.as_str()).collect::<Vec<_>>(), vec!["http://192.168.1.20:8080"]);
    assert_eq!(state.session.remote_host.as_ref().unwrap().id, "host-1");
    assert_eq!(saved.network_hints.len(), 1);

    state.remote_routes_changed(&WsEvent {
        sid: None,
        seq: 0,
        kind: WsEventType::RoutesChanged,
        payload: serde_json::json!({"routes":[{"url":"https://tunnel.example.com","kind":"tunnel","source":"advertised"}]}),
    });
    let saved = state.remote_hosts.get("host-1", crate::ids::now_ms() as u64).unwrap();
    assert!(saved.routes.iter().any(|route| route.url == "https://tunnel.example.com"));

    state.session.remote_host = None;
    state.remote_routes_changed(&WsEvent {
        sid: None,
        seq: 0,
        kind: WsEventType::RoutesChanged,
        payload: serde_json::json!({"routes":[{"url":"https://other.example.com","kind":"tunnel","source":"advertised"}]}),
    });
    let saved = state.remote_hosts.get("host-1", crate::ids::now_ms() as u64).unwrap();
    assert!(!saved.routes.iter().any(|route| route.url == "https://other.example.com"));
}

#[cfg(unix)]
#[test]
fn persistence_refuses_target_symlink_and_ignores_old_temp_symlink() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let root = std::env::temp_dir().join(format!("troupe-r5-symlink-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let victim = root.join("victim");
    std::fs::write(&victim, b"untouched").unwrap();
    let file = root.join("client.json");
    symlink(&victim, file.with_extension("json.tmp")).unwrap();
    super::store::override_file(Some(file.clone()));
    super::store::save(&model::remote::SavedHosts::default());
    assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    std::fs::remove_file(&file).unwrap();
    symlink(&victim, &file).unwrap();
    super::store::save(&model::remote::SavedHosts::default());
    assert!(std::fs::symlink_metadata(&file).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
    super::store::override_file(None);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn route_racing_turns_on_only_with_an_enrolled_device_credential() {
    use client::device::{DeviceAuth, DeviceCredentialStore, MemoryDeviceStore};

    let mut state = State::default();
    let mut hosts = model::remote::SavedHosts::default();
    hosts
        .upsert_host(
            &auth_host(),
            &[
                lan(),
                Route {
                    url: "https://tunnel.example.com".into(),
                    kind: RouteKind::Tunnel,
                    source: RouteSource::Advertised,
                },
            ],
            crate::ids::now_ms() as u64,
        )
        .unwrap();
    state.remote_hosts = hosts;

    let store = std::sync::Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    let config = client::Config {
        base_url: "http://192.168.1.20:8080".into(),
        token: Some("shared-token".into()),
        device_id: "install-device".into(),
        client_instance_id: "tab".into(),
        seed: 1,
        expected_host_id: None,
        host_local: None,
        device: Some(auth.clone()),
    };
    assert!(state.route_race_config(&config).is_none(), "no credential means no race");

    let mut record = client::device::generate_device_key().unwrap();
    record.host_public_spki = Some("spki-1".into());
    record.credential = Some("credential".into());
    record.device_id = Some("registry-device".into());
    store.save("host-1", &record);
    let race = state.route_race_config(&config).expect("credential enables the race");
    assert_eq!(race.host_id, "host-1");
    assert_eq!(race.public_spki, "spki-1");
    assert_eq!(race.routes.len(), 2);
    let challenge = troupe_protocol::ws::AuthChallenge {
        version: 2,
        host_id: "host-1".into(),
        public_spki: "spki-1".into(),
        nonce: "nonce".into(),
        expires_at: 1,
        carrier: "ws".into(),
    };
    let payload = (race.authenticate_payload)(&challenge).unwrap();
    assert_eq!(payload["credential"], serde_json::json!("credential"));
    assert_eq!(payload["deviceId"], serde_json::json!("registry-device"));
    assert_eq!(payload["clientInstanceId"], serde_json::json!("tab"));
    assert!(payload.get("token").is_none(), "the shared bearer token is never in a route payload");
}

#[test]
fn build_switch_url_replaces_or_clears_troupe_host_id() {
    assert_eq!(
        super::build_switch_url("https://a.example/?foo=1&troupeHostId=host-a#chat", "host-b", true).as_deref(),
        Some("https://a.example/?foo=1&troupeHostId=host-b#chat")
    );
    assert_eq!(
        super::build_switch_url("https://a.example/?foo=1&troupeHostId=host-a#chat", "host-b", false).as_deref(),
        Some("https://a.example/?foo=1#chat")
    );
    assert_eq!(
        super::build_switch_url("https://a.example/?troupeHostId=host-a", "local", true).as_deref(),
        Some("https://a.example/")
    );
}

#[test]
fn resolve_web_base_url_selects_saved_host_route_and_blocks_mixed_content_on_https() {
    let mut hosts = model::remote::SavedHosts::default();
    hosts
        .upsert_host(
            &auth_host(),
            &[
                lan(),
                Route {
                    url: "https://host-1.trycloudflare.com".into(),
                    kind: RouteKind::Tunnel,
                    source: RouteSource::Advertised,
                },
            ],
            1_700_000_000_000,
        )
        .unwrap();
    assert_eq!(
        super::resolve_web_base_url(
            "https://origin-a.example",
            "host-1",
            None,
            &hosts,
            Some("https:"),
            1_700_000_000_000,
        ),
        super::WebBaseUrlResolution::Url("https://host-1.trycloudflare.com".into())
    );
    assert_eq!(
        super::resolve_web_base_url(
            "https://origin-a.example",
            "local",
            None,
            &hosts,
            Some("https:"),
            1_700_000_000_000,
        ),
        super::WebBaseUrlResolution::Url("https://origin-a.example".into())
    );
    assert_eq!(
        super::resolve_web_base_url(
            "https://origin-a.example",
            "missing-host",
            None,
            &hosts,
            Some("https:"),
            1_700_000_000_000,
        ),
        super::WebBaseUrlResolution::Url("https://origin-a.example".into())
    );

    // An HTTPS page must never fall back to an insecure http:// LAN route.
    let mut lan_only = model::remote::SavedHosts::default();
    lan_only
        .upsert_host(&auth_host(), &[lan()], 1_700_000_000_000)
        .unwrap();
    assert_eq!(
        super::resolve_web_base_url(
            "https://origin-a.example",
            "host-1",
            None,
            &lan_only,
            Some("https:"),
            1_700_000_000_000,
        ),
        super::WebBaseUrlResolution::BlockedMixedContent {
            host_id: "host-1".into(),
            reason: model::remote::MIXED_CONTENT_ROUTE_REASON,
        }
    );
    // An HTTP page may still use the http:// LAN route.
    assert_eq!(
        super::resolve_web_base_url(
            "http://origin-a.local:8190",
            "host-1",
            None,
            &lan_only,
            Some("http:"),
            1_700_000_000_000,
        ),
        super::WebBaseUrlResolution::Url("http://192.168.1.20:8080".into())
    );
}

/// A thread window's list is from when it opened; the main window may have removed a computer since.
#[test]
fn a_thread_window_leaves_the_saved_computers_to_the_main_window() {
    let _lock = STORE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("troupe-popout-hosts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::remote_hosts::store::override_file(Some(root.join("remote").join("client.json")));
    let reply = client::ws::AuthenticatedReply { host: Some(auth_host()), routes: Some(vec![lan()]), ..Default::default() };
    let now = crate::ids::now_ms() as u64;

    let mut popped = State::default();
    popped.route = crate::Route::ThreadWindow("s1".into());
    popped.remote_authenticated(&reply);
    assert!(popped.session.remote_host.is_some(), "the link knows its computer");
    assert!(crate::remote_hosts::load().get("host-1", now).is_none(), "and writes none");

    let mut main = State::default();
    main.remote_authenticated(&reply);
    assert!(crate::remote_hosts::load().get("host-1", now).is_some());
    crate::remote_hosts::store::override_file(None);
    let _ = std::fs::remove_dir_all(root);
}

/// A page served by a host talks to that host over its own address, whatever routes are saved.
#[test]
fn the_host_that_served_the_page_is_reached_over_the_page() {
    let mut hosts = model::remote::SavedHosts::default();
    hosts.upsert_host(&auth_host(), &[Route { url: "https://host-1.trycloudflare.com".into(), kind: RouteKind::Tunnel, source: RouteSource::Advertised }], 1_700_000_000_000).unwrap();
    let reached = |page: Option<&str>| super::resolve_web_base_url("https://x.example", "host-1", page, &hosts, Some("https:"), 1_700_000_000_000);
    assert_eq!(reached(Some("host-1")), super::WebBaseUrlResolution::Url("https://x.example".into()));
    assert_eq!(reached(Some("host-2")), super::WebBaseUrlResolution::Url("https://host-1.trycloudflare.com".into()), "another host keeps its routes");
}
