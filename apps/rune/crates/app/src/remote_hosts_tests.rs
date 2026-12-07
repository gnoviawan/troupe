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
    state.server = "http://127.0.0.1:8190".into();
    state.remote_authenticated(&client::ws::AuthenticatedReply {
        host: Some(auth_host()),
        routes: Some(vec![lan()]),
        ..Default::default()
    });

    let now = crate::ids::now_ms() as u64;
    let saved = state.remote_hosts.get("host-1", now).expect("host saved");
    assert_eq!(saved.public_spki, "spki-1");
    assert_eq!(saved.routes.iter().map(|route| route.url.as_str()).collect::<Vec<_>>(), vec!["http://192.168.1.20:8080"]);
    assert_eq!(state.remote_host.as_ref().unwrap().id, "host-1");
    assert_eq!(saved.network_hints.len(), 1);

    state.remote_routes_changed(&WsEvent {
        sid: None,
        seq: 0,
        kind: WsEventType::RoutesChanged,
        payload: serde_json::json!({"routes":[{"url":"https://tunnel.example.com","kind":"tunnel","source":"advertised"}]}),
    });
    let saved = state.remote_hosts.get("host-1", crate::ids::now_ms() as u64).unwrap();
    assert!(saved.routes.iter().any(|route| route.url == "https://tunnel.example.com"));

    state.remote_host = None;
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
    let _guard = STORE_TEST_LOCK.lock().unwrap();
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
