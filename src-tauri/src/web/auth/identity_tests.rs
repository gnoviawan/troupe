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
        can_approve: true,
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

#[test]
fn rename_changes_only_the_display_name() {
    let dir = tempfile::tempdir().unwrap();
    let first = HostIdentity::load_or_create(dir.path(), LEGACY_DEFAULT_NAME).unwrap();
    let renamed = HostIdentity::rename(dir.path(), "  HOME\n ").unwrap();
    assert_eq!(renamed.display_name, "HOME");
    assert_eq!(renamed.id, first.id);
    assert_eq!(renamed.public_spki, first.public_spki);
    assert_eq!(renamed.private_pkcs8, first.private_pkcs8);
    assert_eq!(renamed.generation, first.generation);
    let reloaded = HostIdentity::load_existing(dir.path()).unwrap();
    assert_eq!(reloaded.display_name, "HOME");
}

#[test]
fn rename_refuses_an_empty_name_and_caps_length() {
    let dir = tempfile::tempdir().unwrap();
    HostIdentity::load_or_create(dir.path(), "HOME").unwrap();
    assert!(matches!(HostIdentity::rename(dir.path(), " \t "), Err(Error::Corrupt)));
    assert_eq!(HostIdentity::load_existing(dir.path()).unwrap().display_name, "HOME");
    let long = "x".repeat(200);
    let renamed = HostIdentity::rename(dir.path(), &long).unwrap();
    assert_eq!(renamed.display_name.chars().count(), MAX_DISPLAY_NAME_CHARS);
}

#[test]
fn rename_without_an_identity_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let error = HostIdentity::rename(dir.path(), "HOME").unwrap_err();
    assert!(matches!(error, Error::Io(ref e) if e.kind() == std::io::ErrorKind::NotFound));
}

#[test]
fn clean_display_name_strips_controls_and_trims() {
    assert_eq!(clean_display_name("\u{7}studio-mac \n").as_deref(), Some("studio-mac"));
    assert_eq!(clean_display_name("   "), None);
}

#[test]
fn shared_auth_renames_in_memory_and_migrates_the_legacy_name() {
    let dir = tempfile::tempdir().unwrap();
    HostIdentity::load_or_create(dir.path(), LEGACY_DEFAULT_NAME).unwrap();
    crate::web::auth::connect_grant::ConnectConfigFile {
        display_name: Some("HOME".into()),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    let auth = crate::web::auth::principal::RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert_eq!(auth.host().display_name, "HOME");
    auth.rename_host("studio-mac").unwrap();
    assert_eq!(auth.host().display_name, "studio-mac");
    assert_eq!(HostIdentity::load_existing(dir.path()).unwrap().display_name, "studio-mac");
}

#[test]
fn rename_waits_for_a_held_identity_lock() {
    let dir = tempfile::tempdir().unwrap();
    HostIdentity::load_or_create(dir.path(), "HOME").unwrap();
    let remote = dir.path().join("remote");
    let held = super::lock_identity(&remote).unwrap();
    let path = dir.path().to_path_buf();
    let renamer = std::thread::spawn(move || HostIdentity::rename(&path, "studio-mac").unwrap());
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(!renamer.is_finished(), "rename must wait for the lock");
    assert_eq!(HostIdentity::load_existing(dir.path()).unwrap().display_name, "HOME");
    drop(held);
    assert_eq!(renamer.join().unwrap().display_name, "studio-mac");
}
