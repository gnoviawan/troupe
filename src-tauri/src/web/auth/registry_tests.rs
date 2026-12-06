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
    registry.upsert(dir.path(), Device { id: "device-1".into(), name: "Phone".into(), platform: "web".into(), first_seen: 1, last_seen: 2, access: Access::ViewOnly, approval: Approval::Pending, public_spki: "secret-key".into(), credential_hash: credential.hash(), revoked: false, approval_code_hash: None }).unwrap();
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
            approval_code_hash: None,
        }],
    };
    stale.save(dir.path()).unwrap();
    let loaded = DeviceRegistry::load(dir.path()).unwrap();
    assert!(loaded.devices.is_empty());
    assert!(loaded.require_approval);
    assert_eq!(loaded.identity_generation, reset.generation);
}
