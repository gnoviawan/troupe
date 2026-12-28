use super::subscriptions::*;
use crate::web::auth::{principal::{DevicePrincipal, RemoteAuth}, registry::{Access, Approval, Device, DeviceOrigin}};
fn fixture() -> (tempfile::TempDir, std::sync::Arc<RemoteAuth>, DevicePrincipal) {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    for id in ["phone", "other"] {
        auth.registry.write().upsert(dir.path(), Device { id: id.into(), name: "Phone".into(), platform: "web".into(), first_seen: 1, last_seen: 1, access: Access::ViewOnly, approval: Approval::Approved, public_spki: "public".into(), credential_hash: "hash".into(), revoked: false, can_approve: None, approval_code_hash: None, origin: DeviceOrigin::Paired, legacy_device_id: None }).unwrap();
    }
    let principal = DevicePrincipal::Device { device_id: "phone".into(), access: Access::ViewOnly, approval: Approval::Approved };
    (dir, auth, principal)
}
fn valid(endpoint: &str) -> troupe_protocol::ws::PushSubscribePayload {
    serde_json::from_value(serde_json::json!({"deviceId":"other", "subscription":{"endpoint":endpoint,"keys":{"p256dh":"BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU","auth":"AAAAAAAAAAAAAAAAAAAAAA"}},"origin":"https://phone.example","hideContent":true})).unwrap()
}
#[test]
fn p1b_owner_dedup_limit_restart_revoke() {
    let (dir, auth, principal) = fixture();
    let mut service = Subscriptions::default();
    let id = service.subscribe(&auth, &principal, valid("https://8.8.8.8/one")).unwrap();
    assert_eq!(service.subscribe(&auth, &principal, valid("https://8.8.8.8/one")).unwrap(), id);
    let stored = Stored::load(dir.path(), auth.host().generation).unwrap();
    assert_eq!(stored.subscriptions.len(), 1);
    assert_eq!(stored.subscriptions[0].device_id, "phone");
    let other = DevicePrincipal::Device { device_id: "other".into(), access: Access::ViewOnly, approval: Approval::Approved };
    assert_eq!(service.unsubscribe(&auth, &other, &id), Err("PUSH_NOT_FOUND"));
    for suffix in ["two", "three", "four"] { service.subscribe(&auth, &principal, valid(&format!("https://8.8.8.8/{suffix}"))).unwrap(); }
    assert_eq!(service.subscribe(&auth, &principal, valid("https://8.8.8.8/five")), Err("PUSH_LIMIT"));
    drop(service);
    drop(auth);
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    assert_eq!(Stored::load(dir.path(), auth.host().generation).unwrap().active(&auth.registry.read()).len(), 4);
    auth.revoke("phone").unwrap();
    assert_eq!(Stored::load(dir.path(), auth.host().generation).unwrap().subscriptions.len(), 0);
}
#[test]
fn p1b_validation_literal_codes() {
    let mut p = valid("https://8.8.8.8/push");
    assert_eq!(validate(&p), Ok(()));
    p.subscription.keys.p256dh = "AA".into();
    assert_eq!(validate(&p), Err("PUSH_INVALID_P256DH"));
    p = valid("https://8.8.8.8/push"); p.subscription.keys.auth = "AA".into();
    assert_eq!(validate(&p), Err("PUSH_INVALID_AUTH"));
    assert_eq!(validate(&valid("http://8.8.8.8/push")), Err("PUSH_INVALID_ENDPOINT"));
    assert_eq!(validate(&valid("https://10.0.0.5/push")), Err("PUSH_INVALID_ENDPOINT"));
    p = valid("https://8.8.8.8/push"); p.origin = "https://phone.example/path".into();
    assert_eq!(validate(&p), Err("PUSH_INVALID_ORIGIN"));
    p.origin = "http://localhost:3000".into(); assert_eq!(validate(&p), Ok(()));
    p.subscription.expiration_time = Some(1); assert_eq!(validate(&p), Err("PUSH_INVALID_EXPIRATION"));
    p.subscription.expiration_time = None; p.subscription.endpoint = format!("https://8.8.8.8/{}", "x".repeat(8192));
    assert_eq!(validate(&p), Err("PUSH_TOO_LARGE"));
}
#[test]
fn p1b_pending_rate_generation_corrupt() {
    let (dir, auth, principal) = fixture();
    auth.registry.write().devices[0].approval = Approval::Pending;
    assert_eq!(Subscriptions::default().subscribe(&auth, &principal, valid("https://8.8.8.8/push")), Err("DEVICE_PENDING"));
    auth.registry.write().devices[0].approval = Approval::Approved;
    let mut service = Subscriptions::default();
    for _ in 0..10 { service.subscribe(&auth, &principal, valid("https://8.8.8.8/push")).unwrap(); }
    assert_eq!(service.subscribe(&auth, &principal, valid("https://8.8.8.8/push")), Err("PUSH_RATE_LIMITED"));
    assert_eq!(Stored::load(dir.path(), auth.host().generation + 1).unwrap().subscriptions.len(), 0);
    auth.registry.write().devices[0].revoked = true;
    assert_eq!(Stored::load(dir.path(), auth.host().generation).unwrap().active(&auth.registry.read()).len(), 0);
    std::fs::write(dir.path().join("remote/push.json"), br#"{"version":2,"generation":1,"subscriptions":[]}"#).unwrap();
    assert_eq!(Stored::load(dir.path(), auth.host().generation).err(), Some("PUSH_STORAGE"));
    std::fs::write(dir.path().join("remote/push.json"), b"corrupt").unwrap();
    assert_eq!(Stored::load(dir.path(), auth.host().generation).err(), Some("PUSH_STORAGE"));
}
#[cfg(unix)]
#[test]
fn p1b_unsafe_storage_is_rejected() {
    use std::os::unix::{fs::{symlink, PermissionsExt}};
    let (dir, auth, principal) = fixture();
    let mut service = Subscriptions::default();
    service.subscribe(&auth, &principal, valid("https://8.8.8.8/push")).unwrap();
    let path = dir.path().join("remote/push.json");
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    let target = dir.path().join("outside.json");
    std::fs::rename(&path, &target).unwrap();
    symlink(&target, &path).unwrap();
    assert_eq!(Stored::load(dir.path(), auth.host().generation).err(), Some("PUSH_STORAGE"));
    std::fs::remove_file(&path).unwrap();
    std::fs::rename(&target, &path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(Stored::load(dir.path(), auth.host().generation).err(), Some("PUSH_STORAGE"));
}
#[test]
fn p1b_owner_can_update_and_remove_subscription() {
    let (dir, auth, principal) = fixture();
    let mut service = Subscriptions::default();
    let id = service.subscribe(&auth, &principal, valid("https://8.8.8.8/push")).unwrap();
    let mut updated = valid("https://8.8.8.8/push");
    updated.hide_content = false;
    assert_eq!(service.subscribe(&auth, &principal, updated).unwrap(), id);
    assert!(!Stored::load(dir.path(), auth.host().generation).unwrap().subscriptions[0].hide_content);
    service.unsubscribe(&auth, &principal, &id).unwrap();
    assert_eq!(Stored::load(dir.path(), auth.host().generation).unwrap().subscriptions.len(), 0);
    assert_eq!(service.unsubscribe(&auth, &principal, &id), Err("PUSH_NOT_FOUND"));
}
#[test]
fn subscribing_again_replaces_the_list_of_pushes_and_keeps_the_id() {
    let (dir, auth, principal) = fixture();
    let mut service = Subscriptions::default();
    let mut subscribe = |kinds: Option<serde_json::Value>| {
        let mut request = serde_json::to_value(valid("https://8.8.8.8/push")).unwrap();
        if let Some(kinds) = kinds { request["kinds"] = kinds; }
        let id = service.subscribe(&auth, &principal, serde_json::from_value(request).unwrap()).unwrap();
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join("remote/push.json")).unwrap()).unwrap();
        assert_eq!(file["subscriptions"].as_array().unwrap().len(), 1);
        assert_eq!(file["subscriptions"][0]["id"], id);
        (id, file["subscriptions"][0].get("kinds").cloned())
    };
    let (id, kinds) = subscribe(Some(serde_json::json!(["permission-needed", "turn-failed"])));
    assert_eq!(kinds, Some(serde_json::json!(["permission-needed", "turn-failed"])));
    assert_eq!(subscribe(Some(serde_json::json!(["question-waiting"]))), (id.clone(), Some(serde_json::json!(["question-waiting"]))));
    assert_eq!(subscribe(Some(serde_json::json!([]))), (id.clone(), Some(serde_json::json!([]))));
    assert_eq!(subscribe(None), (id, None));
}
#[test]
fn p1b_storage_capacity_failure_preserves_restartable_file() {
    let (dir, auth, principal) = fixture();
    let mut service = Subscriptions::default();
    service.subscribe(&auth, &principal, valid("https://8.8.8.8/push")).unwrap();
    let mut stored = Stored::load(dir.path(), auth.host().generation).unwrap();
    let first = stored.subscriptions[0].clone();
    for index in 1..8192 {
        let mut record = first.clone();
        record.id = format!("subscription-{index}");
        record.device_id = format!("device-{index}");
        stored.subscriptions.push(record);
    }
    assert_eq!(stored.save(dir.path()), Err("PUSH_STORAGE"));
    assert_eq!(Stored::load(dir.path(), auth.host().generation).unwrap().subscriptions.len(), 1);
}
#[test]
fn p1b_endpoint_canonicalization_dedupes_and_trailing_slash_is_distinct() {
    let (dir, auth, principal) = fixture();
    let mut service = Subscriptions::default();
    let first = service.subscribe(&auth, &principal, valid("https://PUSH.EXAMPLE:443/push/%7E")).unwrap();
    for endpoint in ["https://push.example./push/%7e", "https://push.example/push/~", "https://PUSH.EXAMPLE./push/%7E"] {
        assert_eq!(service.subscribe(&auth, &principal, valid(endpoint)), Ok(first.clone()));
    }
    let stored = Stored::load(dir.path(), auth.host().generation).unwrap();
    assert_eq!(stored.subscriptions.len(), 1);
    assert_eq!(stored.subscriptions[0].endpoint, "https://push.example/push/~");
    service.subscribe(&auth, &principal, valid("https://push.example/Case?x=%7E")).unwrap();
    service.subscribe(&auth, &principal, valid("https://push.example/a")).unwrap();
    service.subscribe(&auth, &principal, valid("https://push.example/a/")).unwrap();
    let stored = Stored::load(dir.path(), auth.host().generation).unwrap();
    assert_eq!(stored.subscriptions.len(), 4);
    assert!(stored.subscriptions.iter().any(|s| s.endpoint == "https://push.example/Case?x=~"));
    assert!(stored.subscriptions.iter().any(|s| s.endpoint == "https://push.example/a"));
    assert!(stored.subscriptions.iter().any(|s| s.endpoint == "https://push.example/a/"));
    assert_eq!(service.subscribe(&auth, &principal, valid("https://push.example/five")), Err("PUSH_LIMIT"));
}
