use super::*;
use crate::web::auth::identity::HostIdentity;
#[test]
fn credentials_and_revoke() {
    let dir = tempfile::tempdir().unwrap();
    let credential = Credential::generate().unwrap();
    assert!(Credential::verify(credential.expose(), &credential.hash()));
    let mut changed = credential.expose().as_bytes().to_vec();
    changed[0] = if changed[0] == b'A' { b'B' } else { b'A' };
    assert!(!Credential::verify(std::str::from_utf8(&changed).unwrap(), &credential.hash()));
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.upsert(dir.path(), Device { id: "device-1".into(), name: "Phone".into(), platform: "web".into(), first_seen: 1, last_seen: 2, access: Access::ViewOnly, approval: Approval::Pending, public_spki: "secret-key".into(), credential_hash: credential.hash(), revoked: false, can_approve: None, approval_code_hash: None, origin: crate::web::auth::registry::DeviceOrigin::Paired, legacy_device_id: None }).unwrap();
    registry.revoke(dir.path(), "device-1").unwrap();
    let loaded = DeviceRegistry::load(dir.path()).unwrap();
    assert!(loaded.devices[0].revoked);
    let json = serde_json::to_string(&loaded.list_public()).unwrap();
    for secret in ["credential_hash", "credentialHash", "publicSpki", "secret-key", &credential.hash()] { assert!(!json.contains(secret)); }
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dir.path().join("remote/devices.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn stale_registry_generation_loads_empty() {
    let dir = tempfile::tempdir().unwrap();
    let first = HostIdentity::load_or_create(dir.path(), "Host").unwrap();
    let reset = HostIdentity::reset(dir.path()).unwrap();
    let stale = DeviceRegistry {
        host_id: first.id.clone(),
        version: 1,
        require_approval: true,
        identity_generation: first.generation,
        devices: vec![Device {
            id: "device-1".into(),
            name: "Phone".into(),
            platform: "web".into(),
            first_seen: 1,
            last_seen: 2,
            access: Access::ViewOnly,
            approval: Approval::Approved,
            public_spki: "public".into(),
            credential_hash: "hash".into(),
            revoked: false,
            can_approve: None,
            approval_code_hash: None,
            origin: crate::web::auth::registry::DeviceOrigin::Paired,
            legacy_device_id: None,
        }],
        ceiling_capped_devices: vec![],
        forgotten_keys: vec!["forgotten".into()],
        forgotten_compat_ids: vec![],
    };
    stale.save(dir.path()).unwrap();
    let loaded = DeviceRegistry::load(dir.path()).unwrap();
    assert!(loaded.devices.is_empty());
    assert!(loaded.forgotten_keys.is_empty());
    assert!(loaded.require_approval);
    assert_eq!(loaded.identity_generation, reset.generation);
}

#[test]
fn previous_version_without_origin_loads_as_paired() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.upsert(dir.path(), Device {
        id: "device-before-origin".into(),
        name: "Phone".into(),
        platform: "web".into(),
        first_seen: 1,
        last_seen: 2,
        access: Access::ViewOnly,
        approval: Approval::Approved,
        public_spki: "public".into(),
        credential_hash: "hash".into(),
        revoked: false,
        can_approve: None,
        approval_code_hash: None,
        origin: DeviceOrigin::Paired,
        legacy_device_id: None,
    }).unwrap();
    let path = dir.path().join("remote/devices.json");
    let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    json["devices"][0].as_object_mut().unwrap().remove("origin");
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();

    let loaded = DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(loaded.devices.len(), 1);
    assert_eq!(loaded.devices[0].origin, DeviceOrigin::Paired);
}

#[test]
fn compat_public_projection_requires_token_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.upsert(dir.path(), Device {
        id: "legacy-install".into(),
        name: "Legacy device".into(),
        platform: "unknown".into(),
        first_seen: 1,
        last_seen: 2,
        access: Access::ViewOnly,
        approval: Approval::Approved,
        public_spki: String::new(),
        credential_hash: "hash".into(),
        revoked: false,
        can_approve: None,
        approval_code_hash: None,
        origin: DeviceOrigin::Compat,
        legacy_device_id: None,
    }).unwrap();

    let json = serde_json::to_value(&registry.list_public()[0]).unwrap();
    assert_eq!(json["origin"], "compat");
    assert_eq!(json["compat"], true);
    assert_eq!(json["requiresTokenRotation"], true);
}

#[test]
fn a_new_install_asks_before_a_new_device_joins_and_an_existing_host_keeps_its_choice() {
    let fresh = tempfile::tempdir().unwrap();
    assert!(DeviceRegistry::seed_new_install(fresh.path()).unwrap());
    assert!(DeviceRegistry::load(fresh.path()).unwrap().require_approval);
    assert!(!DeviceRegistry::seed_new_install(fresh.path()).unwrap(), "seeds only once");

    let existing = tempfile::tempdir().unwrap();
    let saved = DeviceRegistry::load(existing.path()).unwrap();
    assert!(!saved.require_approval, "an owner who never asked first");
    assert!(!DeviceRegistry::seed_new_install(existing.path()).unwrap());
    assert!(!DeviceRegistry::load(existing.path()).unwrap().require_approval);
}

#[test]
fn a_new_install_takes_the_computers_name_not_host() {
    let linked = tempfile::tempdir().unwrap();
    crate::web::auth::connect_grant::ConnectConfigFile { display_name: Some("Studio Mac".into()), ..Default::default() }
        .save(linked.path())
        .unwrap();
    DeviceRegistry::seed_new_install(linked.path()).unwrap();
    let auth = crate::web::auth::principal::RemoteAuth::shared(linked.path().to_path_buf()).unwrap();
    assert_eq!(auth.host().display_name, "Studio Mac");

    let unlinked = tempfile::tempdir().unwrap();
    DeviceRegistry::seed_new_install(unlinked.path()).unwrap();
    let auth = crate::web::auth::principal::RemoteAuth::shared(unlinked.path().to_path_buf()).unwrap();
    assert_eq!(auth.host().display_name, crate::remote::connect_service::default_host_display_name());
}

#[test]
fn a_first_seed_that_failed_is_redone_before_remote_auth_opens() {
    let dir = tempfile::tempdir().unwrap();
    // A file where `remote/` goes: the first start can't write its registry.
    std::fs::write(dir.path().join("remote"), b"").unwrap();
    assert!(DeviceRegistry::seed_new_install(dir.path()).is_err());
    // Storage recovers before the first device signs in.
    std::fs::remove_file(dir.path().join("remote")).unwrap();
    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert!(auth.with_registry(|registry| registry.require_approval), "new devices still ask before they join");
}

#[test]
fn registries_without_can_approve_migrate_to_unset_so_approving_follows_access() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    for (id, access, approval) in [
        ("approved-full", Access::FullControl, Approval::Approved),
        ("approved-view", Access::ViewOnly, Approval::Approved),
        ("pending-full", Access::FullControl, Approval::Pending),
        ("explicit-off", Access::FullControl, Approval::Approved),
    ] {
        registry.upsert(dir.path(), Device {
            id: id.into(),
            name: "Phone".into(),
            platform: "web".into(),
            first_seen: 1,
            last_seen: 2,
            access,
            approval,
            public_spki: "public".into(),
            credential_hash: "hash".into(),
            revoked: false,
            can_approve: None,
            approval_code_hash: None,
            origin: DeviceOrigin::Paired,
            legacy_device_id: None,
        }).unwrap();
    }
    let path = dir.path().join("remote/devices.json");
    let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for row in json["devices"].as_array_mut().unwrap() {
        let explicit_off = row.get("id").and_then(|id| id.as_str()) == Some("explicit-off");
        let object = row.as_object_mut().unwrap();
        if explicit_off {
            object.insert("canApprove".into(), false.into());
        } else {
            object.remove("canApprove");
        }
    }
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();

    let loaded = DeviceRegistry::load(dir.path()).unwrap();
    let device = |id: &str| loaded.devices.iter().find(|device| device.id == id).unwrap();
    assert!(device("approved-full").can_approve.is_none());
    assert!(device("approved-full").may_approve());
    assert!(device("approved-view").can_approve.is_none());
    assert!(!device("approved-view").may_approve());
    assert!(device("pending-full").can_approve.is_none());
    assert!(!device("pending-full").may_approve());
    assert_eq!(device("explicit-off").can_approve, Some(false));
    assert!(!device("explicit-off").may_approve(), "an explicit owner preference is never overwritten");
}
