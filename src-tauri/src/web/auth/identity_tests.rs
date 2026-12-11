use std::path::Path;

use super::*;
use crate::web::auth::registry::{Access, Approval, Device};

fn write_identity(path: &Path, value: &HostIdentity) -> Vec<u8> {
    let bytes = serde_json::to_vec(value).unwrap();
    std::fs::write(path, &bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    bytes
}

fn corrupted_identity(first: &HostIdentity, private_pkcs8: &str, public_spki: &str) -> HostIdentity {
    HostIdentity {
        private_pkcs8: private_pkcs8.into(),
        public_spki: public_spki.into(),
        ..first.clone()
    }
}

#[test]
fn identity_restart_reset_and_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let first = HostIdentity::load_or_create(dir.path(), "Host").unwrap();
    let second = HostIdentity::load_or_create(dir.path(), "Other").unwrap();
    assert_eq!(first.id, second.id);
    assert_eq!(first.public_spki, second.public_spki);
    assert_eq!(first.generation, 1);
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.require_approval = true;
    registry.save(dir.path()).unwrap();
    registry.upsert(dir.path(), Device {
        id: "device-1".into(),
        name: "Phone".into(),
        platform: "web".into(),
        first_seen: 1,
        last_seen: 2,
        access: Access::FullControl,
        approval: Approval::Approved,
        public_spki: "device-public-key".into(),
        credential_hash: "device-credential-hash".into(),
        revoked: false,
        approval_code_hash: None,
        origin: crate::web::auth::registry::DeviceOrigin::Paired,
        legacy_device_id: None,
    }).unwrap();
    assert_eq!(registry.devices.len(), 1);
    let reset = HostIdentity::reset(dir.path()).unwrap();
    assert_eq!(reset.id, first.id);
    assert_ne!(reset.public_spki, first.public_spki);
    assert_eq!(reset.generation, 2);
    let registry = DeviceRegistry::load(dir.path()).unwrap();
    assert!(registry.devices.is_empty());
    assert!(registry.require_approval);
    let path = dir.path().join("remote/identity.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    for (bytes, unknown) in [("broken", false), ("{\"version\":2}", true)] {
        std::fs::write(&path, bytes).unwrap();
        let error = HostIdentity::load_or_create(dir.path(), "Host").unwrap_err();
        assert!(if unknown { matches!(error, Error::UnknownVersion) } else { matches!(error, Error::Corrupt) });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes);
    }
}

#[test]
fn invalid_key_material_is_corrupt_and_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let first = HostIdentity::load_or_create(dir.path(), "Host").unwrap();
    let other = HostIdentity::generate("Other", 1, "host-id".into()).unwrap();
    let path = dir.path().join("remote/identity.json");
    let cases = [
        corrupted_identity(&first, "", &first.public_spki),
        corrupted_identity(&first, &first.private_pkcs8, ""),
        corrupted_identity(&first, "!!!", &first.public_spki),
        corrupted_identity(&first, &first.private_pkcs8, "!!!"),
        corrupted_identity(&first, "AAAA", &first.public_spki),
        corrupted_identity(&first, &first.private_pkcs8, &other.public_spki),
    ];
    for (index, value) in cases.into_iter().enumerate() {
        let bytes = write_identity(&path, &value);
        let error = HostIdentity::load_or_create(dir.path(), "Host").unwrap_err();
        assert!(matches!(error, Error::Corrupt), "case {index}");
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "case {index}");
    }
}

#[test]
fn corrupt_first_boot_race_winner_is_rejected_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let remote = dir.path().join("remote");
    std::fs::create_dir(&remote).unwrap();
    let path = remote.join("identity.json");
    let other = HostIdentity::generate("Other", 1, "other-id".into()).unwrap();
    let mut winner = HostIdentity::generate("Winner", 1, "winner-id".into()).unwrap();
    winner.public_spki = other.public_spki;
    let bytes = write_identity(&path, &winner);
    let error = HostIdentity::read_first_boot_winner(&path).unwrap_err();
    assert!(matches!(error, Error::Corrupt));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}
