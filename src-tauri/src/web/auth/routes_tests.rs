use super::routes::{lan, normalized};
use troupe_protocol::ws::RouteKind;

#[test]
fn listener_addresses_are_normalized_and_classified() {
    let routes = lan("0.0.0.0:7777".parse().unwrap(), [
        "192.168.1.20".parse().unwrap(), "100.64.1.2".parse().unwrap(),
        "fd7a:115c:a1e0::1".parse().unwrap(), "169.254.1.2".parse().unwrap(),
        "fe80::1".parse().unwrap(), "127.0.0.1".parse().unwrap(),
    ]);
    let mut routes = routes;
    routes.extend(lan("[::]:7777".parse().unwrap(), ["fd7a:115c:a1e0::1".parse().unwrap(), "fe80::1".parse().unwrap()]));
    assert_eq!(serde_json::to_value(routes).unwrap(), serde_json::json!([
        {"url":"http://100.64.1.2:7777","kind":"tailnet","source":"advertised"},
        {"url":"http://192.168.1.20:7777","kind":"lan","source":"advertised"},
        {"url":"http://[fd7a:115c:a1e0::1]:7777","kind":"tailnet","source":"advertised"}
    ]));
}
#[test]
fn public_routes_strip_secrets_and_paths() {
    assert_eq!(serde_json::to_value(normalized("https://user:secret@troupe.example.com/path?token=secret#token=secret", RouteKind::Tunnel)).unwrap(),
        serde_json::json!({"url":"https://troupe.example.com","kind":"tunnel","source":"advertised"}));
    assert_eq!(serde_json::to_value(normalized("https://troupe.example.com", RouteKind::Custom)).unwrap(),
        serde_json::json!({"url":"https://troupe.example.com","kind":"custom","source":"advertised"}));
    assert!(normalized("file:///tmp/secret", RouteKind::Custom).is_none());
}

#[test]
fn pending_and_legacy_principals_never_receive_route_events() {
    use super::{principal::DevicePrincipal, registry::{Access, Approval}};
    let pending = DevicePrincipal::Device { device_id: "pending".into(), access: Access::FullControl, approval: Approval::Pending };
    let legacy = DevicePrincipal::Legacy { device_id: "legacy".into() };
    let dir = tempfile::tempdir().unwrap();
    super::challenge::Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    super::challenge::register_signed_test_device(dir.path(), "approved", "secret", Approval::Approved);
    let auth = super::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.refresh().unwrap();
    let approved = DevicePrincipal::Device { device_id: "approved".into(), access: Access::ViewOnly, approval: Approval::Approved };
    assert!(super::routes::permitted(Some(&approved), Some(&auth)));
    assert!(!super::routes::permitted(Some(&pending), Some(&auth)));
    assert!(!super::routes::permitted(Some(&legacy), Some(&auth)));
    assert!(!super::routes::permitted(None, None));
}

#[test]
fn signed_receipts_advertise_routes_only_after_approval() {
    use super::{challenge::{Challenge, register_signed_test_device}, registry::Approval};
    let dir = tempfile::tempdir().unwrap();
    let mut challenge = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let device = register_signed_test_device(dir.path(), "approved-route", "secret", Approval::Approved);
    let mut expected = lan("0.0.0.0:7777".parse().unwrap(), ["192.168.1.20".parse().unwrap()]);
    expected.push(normalized("https://troupe.example.com/path?token=secret#secret", RouteKind::Tunnel).unwrap());
    super::routes::publish_source(dir.path(), 2382002, expected);
    let mut registry = super::registry::DeviceRegistry::load(dir.path()).unwrap();
    registry.devices.iter_mut().find(|d| d.id == "approved-route").unwrap().access = super::registry::Access::ViewOnly;
    registry.save(dir.path()).unwrap();
    let payload = device.payload(&challenge.payload());
    let (_, reply) = challenge.authenticate(&payload).unwrap();
    assert_eq!(serde_json::to_value(&reply).unwrap()["device"]["access"], "view-only");
    let routes = serde_json::to_value(reply).unwrap()["routes"].as_array().unwrap().clone();
    assert!(routes.contains(&serde_json::json!({"url":"http://192.168.1.20:7777","kind":"lan","source":"advertised"})));
    assert!(routes.contains(&serde_json::json!({"url":"https://troupe.example.com","kind":"tunnel","source":"advertised"})));
    let mut pending = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let device = register_signed_test_device(dir.path(), "pending-route", "pending-secret", Approval::Pending);
    let payload = device.payload(&pending.payload());
    let (_, reply) = pending.authenticate(&payload).unwrap();
    assert!(serde_json::to_value(reply).unwrap().get("routes").is_none());
    super::routes::publish_source(dir.path(), 2382002, Vec::new());
}

#[test]
fn relative_and_absolute_state_dirs_share_one_route_channel() {
    let cwd = std::env::current_dir().unwrap();
    let dir = tempfile::Builder::new()
        .prefix("route-dir-")
        .tempdir_in(&cwd)
        .unwrap();
    let relative = std::path::PathBuf::from(dir.path().file_name().unwrap());
    let key = super::routes::source_key();
    let receiver = super::routes::subscribe(dir.path());
    super::routes::publish_source(
        &relative,
        key,
        vec![normalized("https://relative.example.com", RouteKind::Custom).unwrap()],
    );

    assert_eq!(
        serde_json::to_value(super::routes::current(dir.path())).unwrap(),
        serde_json::json!([
            {"url":"https://relative.example.com","kind":"custom","source":"advertised"}
        ])
    );
    assert!(receiver.has_changed().unwrap());
    let relative_auth = super::principal::RemoteAuth::shared(relative).unwrap();
    let absolute_auth = super::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert!(std::sync::Arc::ptr_eq(&relative_auth, &absolute_auth));
    assert_eq!(
        relative_auth.dir(),
        super::principal::normalized_state_dir(dir.path())
    );
    super::routes::clear_source(key);
}

#[test]
fn different_hosts_do_not_share_routes_or_notifications() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let key = super::routes::source_key();
    let other = super::routes::subscribe(second.path());
    super::routes::publish_source(first.path(), key, vec![normalized("https://isolated.example.com", RouteKind::Custom).unwrap()]);
    assert_eq!(serde_json::to_value(super::routes::current(first.path())).unwrap(), serde_json::json!([
        {"url":"https://isolated.example.com","kind":"custom","source":"advertised"}
    ]));
    assert_eq!(serde_json::to_value(super::routes::current(second.path())).unwrap(), serde_json::json!([]));
    assert!(!other.has_changed().unwrap());
    super::routes::clear_source(key);
}

#[tokio::test]
async fn a_host_serves_its_listener_and_listed_origins_but_never_the_hosted_app() {
    use super::routes::{serves_origin, ListenerRoutes};
    let dir = tempfile::tempdir().unwrap();
    let allowed = crate::web::origin::OriginPolicy::parse_list(
        "https://proxy.example.com,https://app.usetroupe.dev",
    )
    .unwrap();
    let listener = ListenerRoutes::new(dir.path(), "127.0.0.1:8080".parse().unwrap(), allowed);
    for served in ["http://localhost:8080", "https://proxy.example.com"] {
        assert!(serves_origin(dir.path(), served), "{served}");
    }
    for foreign in [
        "http://localhost:9090",
        "https://app.usetroupe.dev",
        "https://elsewhere.example.com",
        "not an origin",
    ] {
        assert!(!serves_origin(dir.path(), foreign), "{foreign}");
    }
    let other = tempfile::tempdir().unwrap();
    assert!(!serves_origin(other.path(), "http://localhost:8080"), "another host's listener");
    drop(listener);
    assert!(!serves_origin(dir.path(), "http://localhost:8080"), "a stopped listener serves nothing");
}
