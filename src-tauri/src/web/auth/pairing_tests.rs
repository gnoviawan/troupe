use super::*;
use crate::web::auth::challenge::{transcript, Challenge};
use crate::web::auth::registry::DeviceRegistry;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::{rand::SystemRandom, signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING}};
use serde_json::{json, Value};

const SPKI_PREFIX: &[u8] = &[48,89,48,19,6,7,42,134,72,206,61,2,1,6,8,42,134,72,206,61,3,1,7,3,66,0];
const KEY: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";

struct TestKey {
    key: EcdsaKeyPair,
    public: String,
}

impl TestKey {
    fn new() -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let mut der = SPKI_PREFIX.to_vec();
        der.extend_from_slice(key.public_key().as_ref());
        Self { key, public: B64.encode(der) }
    }

    fn sign(&self, text: &str) -> String {
        B64.encode(self.key.sign(&SystemRandom::new(), text.as_bytes()).unwrap().as_ref())
    }
}

fn host_principal() -> DevicePrincipal {
    DevicePrincipal::HostLocal {
        device_id: "pairing-test-host".to_string(),
    }
}

fn local_peer() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 0))
}

fn default_flags() -> WriteFlags {
    WriteFlags {
        allow_remote_writes: false,
        shared_live_writes_denied: false,
    }
}

fn signed_payload(challenge: &Value, secret: &str, key: &TestKey, pairing: bool) -> Value {
    let text = transcript(
        challenge["hostId"].as_str().unwrap(),
        challenge["carrier"].as_str().unwrap(),
        challenge["nonce"].as_str().unwrap(),
        secret,
        &key.public,
    );
    let mut payload = json!({
        "version": 2,
        "clientInstanceId": "pairing-test-tab",
        "publicSpki": key.public,
        "signature": key.sign(&text),
        "name": "Alice phone",
        "platform": "ios",
    });
    if pairing {
        payload["pairingCode"] = json!(secret);
    } else {
        payload["credential"] = json!(secret);
    }
    payload
}

fn redeem_with_challenge(dir: &std::path::Path, code: &str, key: &TestKey) -> Result<(Device, troupe_protocol::ws::DeviceAuthenticateReply), crate::web::auth::challenge::Error> {
    // Opt into a loopback write peer explicitly: `Challenge::new` fails closed
    // (non-loopback), and these tests assert the FullControl grant survives.
    let mut challenge = Challenge::new_for_peer(
        dir.to_path_buf(),
        "ws",
        "unknown",
        local_peer(),
        default_flags(),
        RemotePolicy::Unrestricted,
    )
    .unwrap();
    let payload = signed_payload(&challenge.payload(), code, key, true);
    challenge.authenticate(&payload)
}

fn auth_with_credential(dir: &std::path::Path, credential: &str, key: &TestKey, device_id: &str) -> bool {
    let mut challenge = Challenge::new(dir.to_path_buf(), "ws").unwrap();
    let mut payload = signed_payload(&challenge.payload(), credential, key, false);
    payload["deviceId"] = json!(device_id);
    challenge.authenticate(&payload).is_ok()
}

#[test]
fn pairing_url_uses_literal_fingerprint_and_replaces_share_fragment() {
    let url = pairing_url(
        "https://host.example/#token=legacy-secret",
        "pairing-code",
        "host-id",
        KEY,
    )
    .unwrap();
    assert_eq!(
        url,
        "https://host.example/#pair=pairing-code&host=host-id&key=XNJS-wzokyQ2-vjM0QQJgQ"
    );
    assert!(!url.contains("legacy-secret"));
}

#[test]
fn redeem_once_recovers_same_key_and_credential_then_authenticates() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let start = crate::web::auth::challenge::now();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, start, RemotePolicy::Unrestricted)
        .unwrap();
    assert_eq!(grant.expires_at, start + 120_000);
    assert_eq!(grant.code.len(), 43);
    let key = TestKey::new();
    let (device, reply) = redeem_with_challenge(dir.path(), &grant.code, &key).unwrap();
    assert_eq!(device.name, "Alice phone");
    assert_eq!(device.platform, "ios");
    assert_eq!(device.approval, Approval::Approved);
    assert_eq!(device.access, Access::FullControl);
    assert!(device.may_approve(), "a full-control pairing starts with approval answers on");
    let credential = reply.credential.clone().unwrap();
    assert_eq!(credential.len(), 43);
    assert!(auth_with_credential(dir.path(), &credential, &key, &device.id));
    let stored = DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(stored.devices.len(), 1);
    assert!(!stored.devices[0].credential_hash.contains(&credential));
    assert_ne!(stored.devices[0].credential_hash, credential);

    let (again_device, again_reply) = redeem_with_challenge(dir.path(), &grant.code, &key).unwrap();
    assert_eq!(again_device.id, device.id);
    assert_eq!(again_reply.credential.unwrap(), credential);
    assert_eq!(DeviceRegistry::load(dir.path()).unwrap().devices.len(), 1);

    let other = TestKey::new();
    let error = redeem_with_challenge(dir.path(), &grant.code, &other).unwrap_err();
    assert_eq!(error, crate::web::auth::challenge::Error::Pairing(Error::WrongKey));
    assert_eq!(DeviceRegistry::load(dir.path()).unwrap().devices.len(), 1);
}

#[test]
fn challenge_new_fails_closed_capping_full_control_grants_to_view_only() {
    // `Challenge::new` must not hand tests a write-capable write_peer: a
    // FullControl pairing code redeemed through it is capped to view-only,
    // exactly like a remote peer under `allow_remote_writes: false`.
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(
            &host_principal(),
            Access::FullControl,
            crate::web::auth::challenge::now(),
            RemotePolicy::Unrestricted,
        )
        .unwrap();
    let key = TestKey::new();
    let mut challenge = Challenge::new(dir.path().to_path_buf(), "ws")
        .unwrap()
        .with_policy_for_test(RemotePolicy::Unrestricted);
    let payload = signed_payload(&challenge.payload(), &grant.code, &key, true);
    let (device, _) = challenge.authenticate(&payload).unwrap();
    assert_eq!(device.access, Access::ViewOnly);
    assert!(!device.may_approve(), "the capability never escapes the view-only cap");
}

#[test]
fn same_key_recovery_rechecks_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    let redemption = auth
        .redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted)
        .unwrap();
    auth.revoke(&redemption.device.id).unwrap();
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 3_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::Revoked
    );
}

fn move_recovery_into_uncertain(auth: &RemoteAuth, code: &str, redemption: &PairingRedemption, expires_at: u64) {
    let hash = secret_hash(code);
    let mut pairing = auth.pairing.lock();
    assert!(pairing.recovery.remove(&hash).is_some());
    pairing.uncertain.insert(
        hash,
        UncertainRedemption {
            device: redemption.device.clone(),
            credential: redemption.credential.clone(),
            approval_code: redemption.approval_code.clone(),
            expires_at,
        },
    );
}

#[test]
fn uncertain_save_outcome_recovers_same_credential_without_a_second_device() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    let first = auth
        .redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted)
        .unwrap();
    move_recovery_into_uncertain(&auth, &grant.code, &first, 122_000);

    let retry = auth
        .redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 3_000, RemotePolicy::Unrestricted)
        .unwrap();
    assert!(retry.recovered);
    assert_eq!(retry.device.id, first.device.id);
    assert_eq!(retry.credential, first.credential);
    assert_eq!(DeviceRegistry::load(dir.path()).unwrap().devices.len(), 1);
    assert!(!auth.pairing.lock().uncertain.contains_key(&secret_hash(&grant.code)));
}

#[test]
fn uncertain_save_outcome_fails_closed_until_the_registry_matches() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    let first = auth
        .redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted)
        .unwrap();
    move_recovery_into_uncertain(&auth, &grant.code, &first, 122_000);

    // The exact device is not visible in the durable registry, so the write
    // outcome is still unresolved. The burned code must fail closed rather
    // than re-enter the fresh-device path.
    let mut missing = DeviceRegistry::load(dir.path()).unwrap();
    missing.devices.clear();
    missing.save(dir.path()).unwrap();
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 3_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::Unavailable
    );
    assert!(DeviceRegistry::load(dir.path()).unwrap().devices.is_empty());
    assert!(auth.pairing.lock().uncertain.contains_key(&secret_hash(&grant.code)));
    assert!(!auth.pairing.lock().recovery.contains_key(&secret_hash(&grant.code)));
}

#[test]
fn expired_code_is_refused_after_the_literal_ttl() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    let error = auth
        .redeem_pairing(
            &grant.code,
            KEY,
            Some("Alice phone"),
            Some("ios"),
            "peer",
            local_peer(),
            default_flags(),
            121_001,
            RemotePolicy::Unrestricted,
        )
        .unwrap_err();
    assert_eq!(error, Error::ExpiredCode);
}

#[test]
fn concurrent_redemption_creates_exactly_one_device() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    let first = TestKey::new();
    let second = TestKey::new();
    let outcomes = std::thread::scope(|scope| {
        let one = scope.spawn(|| {
            auth.redeem_pairing(&grant.code, &first.public, Some("One"), Some("ios"), "one", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted)
        });
        let two = scope.spawn(|| {
            auth.redeem_pairing(&grant.code, &second.public, Some("Two"), Some("android"), "two", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted)
        });
        [one.join().unwrap(), two.join().unwrap()]
    });
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert_eq!(DeviceRegistry::load(dir.path()).unwrap().devices.len(), 1);
}

#[test]
fn approval_mode_creates_pending_device_with_six_digit_code() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.require_approval = true;
    registry.save(dir.path()).unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    let redemption = auth
        .redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted)
        .unwrap();
    assert_eq!(redemption.device.approval, Approval::Pending);
    let code = redemption.approval_code.unwrap();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|byte| byte.is_ascii_digit()));
}

#[test]
fn policy_off_refuses_and_view_only_caps_the_grant() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    assert_eq!(
        auth.create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Off).unwrap_err(),
        Error::PolicyOff
    );
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::ViewOnly)
        .unwrap();
    assert_eq!(grant.access, Access::ViewOnly);
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Off).unwrap_err(),
        Error::PolicyOff
    );
    let redemption = auth
        .redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::ViewOnly)
        .unwrap();
    assert_eq!(redemption.device.access, Access::ViewOnly);
}

#[test]
fn device_field_limits_are_literal() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    let long_name = "x".repeat(81);
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some(&long_name), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::InvalidDeviceField
    );
    let long_platform = "x".repeat(41);
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some(&long_platform), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::InvalidDeviceField
    );
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice\u{202e} phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::InvalidDeviceField
    );
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice\u{200b}phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::InvalidDeviceField
    );
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice\u{00ad}phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::InvalidDeviceField
    );
}

#[test]
fn redemption_attempt_limits_are_literal_per_peer_and_global() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    for _ in 0..10 {
        assert_eq!(
            auth.redeem_pairing("wrong-code", KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
            Error::InvalidCode
        );
    }
    assert_eq!(
        auth.redeem_pairing("wrong-code", KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::RateLimited
    );

    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    for attempt in 0..60 {
        let peer = format!("peer-{attempt}");
        assert_eq!(
            auth.redeem_pairing("wrong-code", KEY, Some("Alice phone"), Some("ios"), &peer, local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
            Error::InvalidCode
        );
    }
    assert_eq!(
        auth.redeem_pairing("wrong-code", KEY, Some("Alice phone"), Some("ios"), "peer-60", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::RateLimited
    );
}

#[test]
fn relay_pairing_attempts_have_their_own_budget_and_never_block_lan_or_tunnel_pairing() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let attempt = |peer: &str| {
        auth.redeem_pairing("wrong-code", KEY, Some("Alice phone"), Some("ios"), peer, local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err()
    };
    // One relay channel is limited like one peer.
    for _ in 0..10 {
        assert_eq!(attempt("relay:chan-0"), Error::InvalidCode);
    }
    assert_eq!(attempt("relay:chan-0"), Error::RateLimited);
    // Fresh relay channels share one relay-wide budget of 60 (11 spent above,
    // the refused attempt included).
    for channel in 1..=4 {
        for _ in 0..10 {
            assert_eq!(attempt(&format!("relay:chan-{channel}")), Error::InvalidCode);
        }
    }
    for _ in 0..9 {
        assert_eq!(attempt("relay:chan-5"), Error::InvalidCode);
    }
    assert_eq!(attempt("relay:chan-99"), Error::RateLimited, "the relay-wide budget is spent");
    // The flood took nothing from LAN or tunnel pairing (#2844 review): the
    // loopback peer and the global budget are untouched.
    assert_eq!(attempt("127.0.0.1"), Error::InvalidCode);
    for n in 0..59 {
        assert_eq!(attempt(&format!("198.51.100.{n}")), Error::InvalidCode);
    }
    assert_eq!(attempt("203.0.113.200"), Error::RateLimited, "the LAN/tunnel global budget is still 60");
}

#[test]
fn pending_device_cap_is_literal() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.require_approval = true;
    registry.devices = (0..MAX_PENDING_DEVICES)
        .map(|index| Device {
            id: format!("pending-{index}"),
            name: "Pending device".into(),
            platform: "test".into(),
            first_seen: 0,
            last_seen: 0,
            access: Access::FullControl,
            approval: Approval::Pending,
            public_spki: KEY.into(),
            credential_hash: "hash".into(),
            revoked: false,
            can_approve: None,
            approval_code_hash: None,
            origin: crate::web::auth::registry::DeviceOrigin::Paired,
            legacy_device_id: None,
        })
        .collect();
    registry.save(dir.path()).unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let grant = auth
        .create_pairing(&host_principal(), Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    assert_eq!(
        auth.redeem_pairing(&grant.code, KEY, Some("Alice phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted).unwrap_err(),
        Error::PendingLimit
    );
}

#[test]
fn proxied_loopback_pairing_redemption_intersects_write_policy() {
    use crate::web::capabilities::effective_peer;
    for (header, allow_remote_writes, shared_live_writes_denied, granted, expected) in [
        (Some("cf-connecting-ip"), false, false, Access::FullControl, Access::ViewOnly),
        (Some("x-forwarded-for"), false, false, Access::FullControl, Access::ViewOnly),
        (Some("cf-connecting-ip"), true, false, Access::FullControl, Access::FullControl),
        (Some("cf-connecting-ip"), true, true, Access::FullControl, Access::ViewOnly),
        (None, false, false, Access::FullControl, Access::FullControl),
        (None, false, false, Access::ViewOnly, Access::ViewOnly),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
        let grant = auth
            .create_pairing(&host_principal(), granted, 1_000, RemotePolicy::Unrestricted)
            .unwrap();
        let mut headers = axum::http::HeaderMap::new();
        if let Some(name) = header {
            headers.insert(name, "127.0.0.1".parse().unwrap());
        }
        let write_peer = effective_peer(SocketAddr::from(([127, 0, 0, 1], 4321)), &headers);
        let flags = WriteFlags {
            allow_remote_writes,
            shared_live_writes_denied,
        };
        // Pass a loopback rate-limit identity to prove write_peer, not rate_peer, governs access.
        let redemption = auth
            .redeem_pairing(
                &grant.code,
                KEY,
                Some("Alice phone"),
                Some("ios"),
                "127.0.0.1",
                write_peer,
                flags,
                2_000,
                RemotePolicy::Unrestricted,
            )
            .unwrap();
        assert_eq!(redemption.device.access, expected);
        let stored = DeviceRegistry::load(dir.path()).unwrap();
        assert_eq!(stored.devices.len(), 1);
        assert_eq!(stored.devices[0].access, expected);
    }
}

/// The stored `can_approve` of a device paired with a full-control code of
/// "issuer", after `change` ran between the code and its redemption.
fn paired_by(can_approve: Option<bool>, change: impl FnOnce(&RemoteAuth)) -> Option<bool> {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let issuer = Device {
        id: "issuer".into(),
        name: "Issuer".into(),
        platform: "ios".into(),
        first_seen: 1,
        last_seen: 1,
        can_approve,
        access: Access::FullControl,
        approval: Approval::Approved,
        public_spki: "issuer-public".into(),
        credential_hash: "issuer-hash".into(),
        revoked: false,
        approval_code_hash: None,
        origin: crate::web::auth::registry::DeviceOrigin::Paired,
        legacy_device_id: None,
    };
    auth.registry.write().upsert(dir.path(), issuer).unwrap();
    let principal = DevicePrincipal::Device {
        device_id: "issuer".into(),
        access: Access::FullControl,
        approval: Approval::Approved,
    };
    let grant = auth
        .create_pairing(&principal, Access::FullControl, 1_000, RemotePolicy::Unrestricted)
        .unwrap();
    change(&auth);
    let paired = auth
        .redeem_pairing(&grant.code, KEY, Some("New phone"), Some("ios"), "peer", local_peer(), default_flags(), 2_000, RemotePolicy::Unrestricted)
        .unwrap()
        .device;
    assert_eq!(paired.access, Access::FullControl, "pairing itself still works");
    let stored = DeviceRegistry::load(dir.path()).unwrap();
    let stored = stored.devices.iter().find(|device| device.id == paired.id).unwrap();
    assert_eq!(stored.can_approve, paired.can_approve);
    paired.can_approve
}

#[test]
fn a_device_paired_by_one_that_may_not_approve_starts_with_approving_off() {
    assert_eq!(paired_by(None, |_| {}), None);
    assert_eq!(paired_by(Some(false), |_| {}), Some(false));
    // Turned off, or removed, after the code was made.
    let off = |auth: &RemoteAuth| auth.registry.write().set_can_approve(auth.dir(), "issuer", false).unwrap();
    assert_eq!(paired_by(None, off), Some(false));
    assert_eq!(paired_by(None, |auth| { auth.revoke("issuer").unwrap(); }), Some(false));
}
