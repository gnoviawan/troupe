use super::*;
use super::super::registry::Access;

fn fixture() -> (Challenge, DeviceRegistry, Value) {
    let key = KEY.to_string();
    let scratch = tempfile::tempdir().unwrap();
    let auth = crate::web::auth::principal::RemoteAuth::shared(scratch.path().to_path_buf()).unwrap();
    let challenge = Challenge {
        host: HostIdentity { version: 1, id: "host".into(), private_pkcs8: String::new(), public_spki: key.clone(), display_name: "Host".into(), generation: 1 },
        auth,
        carrier: "ws".into(),
        rate_peer: "test".into(),
        write_peer: SocketAddr::from(([127, 0, 0, 1], 0)),
        write_flags: WriteFlags { allow_remote_writes: false, shared_live_writes_denied: false },
        nonce: "nonce".into(),
        expires: 30_000,
        consumed: false,
        policy: RemotePolicy::Unrestricted,
    };
    let registry = DeviceRegistry { devices: vec![Device { id: "device".into(), name: "Device".into(), platform: "test".into(), first_seen: 0, last_seen: 0, access: Access::FullControl, approval: Approval::Approved, public_spki: key.clone(), credential_hash: B64.encode(Sha256::digest(b"credential")), revoked: false, can_approve: None, approval_code_hash: None, origin: crate::web::auth::registry::DeviceOrigin::Paired, legacy_device_id: None }], ..Default::default() };
    (challenge, registry, json!({"version":2,"credential":"credential","publicSpki":key,"signature":SIGNATURE,"clientInstanceId":"tab"}))
}
const KEY: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";
const SIGNATURE: &str = "-FT-MZbHoou16DqxTQXNjlAzM5erWKxZnFtFN_AqfHm1iHMQZ7r01psIRV0PCn6nVkP3YfWC97amguJQo2Al5w";
#[test]
fn literal_transcript_signature_and_replay() {
    assert_eq!(transcript("host", "ws", "nonce", "credential", KEY), "troupe-auth-v2\nhost\nws\nnonce\n4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\njtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo");
    let (mut c, r, p) = fixture();
    assert_eq!(c.verify(&p, &r, 30_000).unwrap().id, "device");
    assert_eq!(c.verify(&p, &r, 30_000).unwrap_err(), Error::Replay);
}
#[test]
fn typed_refusals() {
    let (mut c, r, p) = fixture();
    assert_eq!(c.verify(&p, &r, 30_001).unwrap_err(), Error::Expired);
    let (mut c, r, p) = fixture(); c.carrier = "terminal/ws".into();
    assert_eq!(c.verify(&p, &r, 1).unwrap_err(), Error::InvalidSignature);
    let (mut c, mut r, p) = fixture(); r.devices[0].revoked = true;
    assert_eq!(c.verify(&p, &r, 1).unwrap_err(), Error::Revoked);
    let (mut c, mut r, p) = fixture(); r.devices[0].approval = Approval::Rejected;
    assert_eq!(c.verify(&p, &r, 1).unwrap_err(), Error::NotApproved);
    let (mut c, mut r, p) = fixture(); r.devices[0].approval = Approval::Pending;
    assert_eq!(c.verify(&p, &r, 1).unwrap().id, "device");
    let (mut c, r, mut p) = fixture(); p["credential"] = json!("unknown");
    assert_eq!(c.verify(&p, &r, 1).unwrap_err(), Error::UnknownCredential);
    let (mut c, r, mut p) = fixture(); p["publicSpki"] = json!("MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEfPJ7GI0DT36KUjgDBLUaw8CJaeJ38hs1pgtI_EdmmXgHd1UQ247QQCk9msafdDDbun2t5jzpgimeBLedInhz0Q");
    assert_eq!(c.verify(&p, &r, 1).unwrap_err(), Error::WrongKey);
    for key in ["malformed", "MCowBQYDK2VwAyEAO2onvM62pC1io6jQKm8Nc2UyFXcd4kOmOsBIoYtZ2ik"] {
        let (mut c, r, mut p) = fixture(); p["publicSpki"] = json!(key);
        assert_eq!(c.verify(&p, &r, 1).unwrap_err(), Error::InvalidKey);
    }
}

#[test]
fn stale_registry_generation_rejects_credential() {
    let dir = tempfile::tempdir().unwrap();
    let host = HostIdentity::load_or_create(dir.path(), "Host").unwrap();
    let (mut challenge, mut registry, payload) = fixture();
    registry.identity_generation = host.generation + 1;
    registry.save(dir.path()).unwrap();
    let loaded = DeviceRegistry::load(dir.path()).unwrap();
    assert!(loaded.devices.is_empty());
    assert_eq!(loaded.identity_generation, host.generation);
    assert_eq!(challenge.verify(&payload, &loaded, 1).unwrap_err(), Error::UnknownCredential);
}

#[test]
fn challenge_from_before_reset_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let mut challenge = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    HostIdentity::reset(dir.path()).unwrap();
    assert_eq!(challenge.authenticate(&json!({})).unwrap_err(), Error::Unavailable);
}

#[test]
fn deleted_identity_rejects_surviving_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let host = HostIdentity::load_or_create(dir.path(), "Host").unwrap();
    let (mut challenge, mut registry, payload) = fixture();
    registry.host_id = host.id.clone();
    registry.identity_generation = host.generation;
    registry.require_approval = true;
    registry.save(dir.path()).unwrap();
    std::fs::remove_file(dir.path().join("remote/identity.json")).unwrap();
    let replacement = HostIdentity::load_or_create(dir.path(), "Host").unwrap();
    assert_ne!(replacement.id, host.id);
    let loaded = DeviceRegistry::load(dir.path()).unwrap();
    assert!(loaded.devices.is_empty());
    assert!(loaded.require_approval);
    assert_eq!(challenge.verify(&payload, &loaded, 1).unwrap_err(), Error::UnknownCredential);
}

#[test]
fn literal_http_transcript() {
    assert_eq!(transcript("host", "http", "nonce", "credential", KEY), "troupe-http-auth-v1\nhost\nhttp\nnonce\n4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\njtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo");
}

#[test]
fn expired_http_nonce_is_refused() {
    let (mut challenge, registry, payload) = fixture();
    challenge.carrier = "http".into();
    assert_eq!(challenge.verify(&payload, &registry, 30_001).unwrap_err(), Error::Expired);
}

#[test]
fn literal_http_signature_vector() {
    let (mut c, r, mut p) = fixture();
    c.carrier = "http".into();
    assert_eq!(transcript("host", "http", "nonce", "credential", KEY), "troupe-http-auth-v1\nhost\nhttp\nnonce\n4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\njtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo");
    p["signature"] = json!("IxyR7kYxos3So-C8FIgOr3pjIbMg5Biwgas-lCdvygPDWpSCU1yOQdyYQxifnQZi1S5RiaGYkFef5K8e-CIekA");
    assert_eq!(c.verify(&p, &r, 1).unwrap().id, "device");
}

fn last_seen(dir: &std::path::Path, id: &str) -> u64 {
    DeviceRegistry::load(dir).unwrap().list_public().into_iter().find(|d| d.id == id).unwrap().last_seen
}

#[test]
fn a_device_that_reconnects_with_its_saved_credential_is_seen_now() {
    let dir = tempfile::tempdir().unwrap();
    let mut challenge = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let phone = register_signed_test_device(dir.path(), "phone", "phone-secret", Approval::Approved);
    let before = now();
    challenge.authenticate(&phone.payload(&challenge.payload())).unwrap();
    assert!(last_seen(dir.path(), "phone") >= before, "a phone in daily use is not 'not seen in 30 days'");
}

#[test]
fn a_device_that_reconnects_within_a_minute_does_not_rewrite_its_last_seen() {
    let dir = tempfile::tempdir().unwrap();
    let mut challenge = Challenge::new(dir.path().to_path_buf(), "ws").unwrap();
    let phone = register_signed_test_device(dir.path(), "phone", "phone-secret", Approval::Approved);
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    let recent = now() - 10_000;
    registry.touch_last_seen(dir.path(), "phone", recent).unwrap();
    challenge.authenticate(&phone.payload(&challenge.payload())).unwrap();
    assert_eq!(last_seen(dir.path(), "phone"), recent);
}
