use super::vapid::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
#[test]
fn persistent_key_and_signed_jwt() {
    let dir = tempfile::tempdir().unwrap();
    let key = VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").unwrap();
    assert_eq!(key.public_key(), VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").unwrap().public_key());
    let authorization = key.authorization(&reqwest::Url::parse("https://example.com/push").unwrap()).unwrap();
    let token = authorization.strip_prefix("vapid t=").unwrap().split(", k=").next().unwrap();
    let parts: Vec<_> = token.split('.').collect();
    assert_eq!(B64.decode(parts[0]).unwrap(), br#"{"typ":"JWT","alg":"ES256"}"#);
    let public = VerifyingKey::from_sec1_bytes(&B64.decode(key.public_key()).unwrap()).unwrap();
    public.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &Signature::from_slice(&B64.decode(parts[2]).unwrap()).unwrap()).unwrap();
}
#[test]
fn corrupt_and_unknown_version_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").unwrap();
    let path = dir.path().join("remote/vapid.json");
    std::fs::write(&path, b"invalid").unwrap();
    assert!(matches!(VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").err().unwrap().downcast_ref::<PersistenceError>(), Some(PersistenceError::Corrupt)));
    std::fs::write(&path, br#"{"version":2,"privatePkcs8":"","subject":"mailto:a@example.com"}"#).unwrap();
    assert!(matches!(VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").err().unwrap().downcast_ref::<PersistenceError>(), Some(PersistenceError::UnknownVersion)));
}
#[cfg(unix)]
#[test]
fn owner_only_and_symlink_rejected() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").unwrap();
    let path = dir.path().join("remote/vapid.json");
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    std::fs::rename(&path, dir.path().join("key.json")).unwrap();
    symlink(dir.path().join("key.json"), &path).unwrap();
    assert!(matches!(VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").err().unwrap().downcast_ref::<PersistenceError>(), Some(PersistenceError::UnsafeFile)));
}

#[test]
fn existing_key_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    VapidKey::load_or_create(dir.path(), "mailto:a@example.com").unwrap();
    let path = dir.path().join("remote/vapid.json");
    let before = std::fs::read(&path).unwrap();
    VapidKey::load_or_create(dir.path(), "mailto:b@example.com").unwrap();
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn loose_mode_rejected() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    VapidKey::load_or_create(dir.path(), "mailto:a@example.com").unwrap();
    std::fs::set_permissions(dir.path().join("remote/vapid.json"), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(VapidKey::load_or_create(dir.path(), "mailto:a@example.com").err().unwrap().downcast_ref::<PersistenceError>(), Some(PersistenceError::UnsafeFile)));
}

#[test]
fn mismatched_public_key_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    VapidKey::load_or_create(dir.path(), "mailto:a@example.com").unwrap();
    let path = dir.path().join("remote/vapid.json");
    let mut stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["publicSpki"] = serde_json::json!("mismatch");
    let bytes = serde_json::to_vec(&stored).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    assert!(matches!(VapidKey::load_or_create(dir.path(), "mailto:a@example.com").err().unwrap().downcast_ref::<PersistenceError>(), Some(PersistenceError::Corrupt)));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn unicode_origin_audience() {
    let dir = tempfile::tempdir().unwrap();
    let key = VapidKey::load_or_create(dir.path(), "mailto:a@example.com").unwrap();
    let authorization = key.authorization(&reqwest::Url::parse("https://bücher.example/push").unwrap()).unwrap();
    let claims = authorization.strip_prefix("vapid t=").unwrap().split('.').nth(1).unwrap();
    let claims: serde_json::Value = serde_json::from_slice(&B64.decode(claims).unwrap()).unwrap();
    assert_eq!(claims["aud"], "https://bücher.example");
}

#[cfg(unix)]
#[test]
fn symlinked_remote_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(target.path(), dir.path().join("remote")).unwrap();
    assert!(matches!(VapidKey::load_or_create(dir.path(), "mailto:a@example.com").err().unwrap().downcast_ref::<PersistenceError>(), Some(PersistenceError::UnsafeFile)));
    assert!(!target.path().join("vapid.json").exists());
}

#[test]
fn oversized_key_is_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    VapidKey::load_or_create(dir.path(), "mailto:a@example.com").unwrap();
    std::fs::write(dir.path().join("remote/vapid.json"), vec![b' '; 16 * 1024 + 1]).unwrap();
    assert!(matches!(VapidKey::load_or_create(dir.path(), "mailto:a@example.com").err().unwrap().downcast_ref::<PersistenceError>(), Some(PersistenceError::Corrupt)));
}
