//! Literal device-credential vectors and native store behavior. These values are
//! copied from the server's `challenge_tests.rs`; byte equality is the contract.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use serde_json::json;
use troupe_protocol::ws::AuthChallenge;

use super::*;

const PUBLIC_SPKI: &str =
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q";
const WS_SIGNATURE: &str =
    "-FT-MZbHoou16DqxTQXNjlAzM5erWKxZnFtFN_AqfHm1iHMQZ7r01psIRV0PCn6nVkP3YfWC97amguJQo2Al5w";
const HTTP_SIGNATURE: &str =
    "IxyR7kYxos3So-C8FIgOr3pjIbMg5Biwgas-lCdvygPDWpSCU1yOQdyYQxifnQZi1S5RiaGYkFef5K8e-CIekA";

#[test]
fn a_blank_os_name_is_not_sent_as_the_platform() {
    assert_eq!(platform_label(""), "web");
    assert_eq!(platform_label("linux"), "linux");
    assert!(!device_platform().is_empty());
}

#[test]
fn the_desktop_client_enrolls_as_rune_on_its_os() {
    assert_eq!(native_device_name("windows"), "Rune on Windows");
    assert_eq!(native_device_name("macos"), "Rune on Mac");
    assert_eq!(native_device_name("freebsd"), "Rune");
    #[cfg(windows)]
    assert_eq!(device_name(), "Rune on Windows");
}

fn challenge() -> AuthChallenge {
    AuthChallenge {
        version: 2,
        host_id: "host".into(),
        public_spki: PUBLIC_SPKI.into(),
        nonce: "nonce".into(),
        expires_at: 30_000,
        carrier: "ws".into(),
    }
}

#[test]
fn transcript_is_byte_identical_to_the_server_vector() {
    assert_eq!(
        transcript(&challenge(), "credential", PUBLIC_SPKI),
        concat!(
            "troupe-auth-v2\n",
            "host\n",
            "ws\n",
            "nonce\n",
            "4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\n",
            "jtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo"
        )
    );
    let mut http = challenge();
    http.carrier = "http".into();
    assert_eq!(
        transcript(&http, "credential", PUBLIC_SPKI),
        concat!(
            "troupe-http-auth-v1\n",
            "host\n",
            "http\n",
            "nonce\n",
            "4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\n",
            "jtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo"
        )
    );
}

#[test]
fn the_literal_fixed_width_signature_verifies() {
    let der = B64.decode(PUBLIC_SPKI).unwrap();
    assert_eq!(der.len(), 91);
    let signature = B64.decode(WS_SIGNATURE).unwrap();
    assert_eq!(signature.len(), 64);
    let text = transcript(&challenge(), "credential", PUBLIC_SPKI);
    let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &der[26..]);
    key.verify(text.as_bytes(), &signature).unwrap();

    let mut http = challenge();
    http.carrier = "http".into();
    let http_text = transcript(&http, "credential", PUBLIC_SPKI);
    let http_signature = B64.decode(HTTP_SIGNATURE).unwrap();
    assert_eq!(http_signature.len(), 64);
    key.verify(http_text.as_bytes(), &http_signature).unwrap();
}

#[test]
fn generated_keys_sign_sixty_four_bytes_that_verify() {
    let record = generate_device_key().unwrap();
    let signature = sign_device_challenge(&record, &challenge(), "credential").unwrap();
    let raw = B64.decode(&signature).unwrap();
    assert_eq!(raw.len(), 64);
    let spki = B64.decode(&record.public_spki).unwrap();
    assert_eq!(spki.len(), 91);
    let text = transcript(&challenge(), "credential", &record.public_spki);
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &spki[26..])
        .verify(text.as_bytes(), &raw)
        .unwrap();
}

#[test]
fn pairing_enrollment_uses_the_code_then_stores_credential_and_device_id() {
    let store = Arc::new(MemoryDeviceStore::new());
    let pairing = Pairing {
        code: "pair-secret".into(),
        host_id: "host".into(),
        fingerprint: host_fingerprint(PUBLIC_SPKI).unwrap(),
    };
    let auth = DeviceAuth::with_pairing(store.clone(), pairing);
    let payload = auth.payload(&challenge(), Some("shared-token"), false).unwrap();
    assert_eq!(payload["pairingCode"], json!("pair-secret"));
    assert!(payload.get("credential").is_none());
    assert!(payload.get("token").is_none());
    assert_eq!(payload["version"], json!(2));
    assert_eq!(payload["publicSpki"].as_str().unwrap().len(), 122);

    auth.enrolled(
        "host",
        &json!({"credential":"device-credential","device":{"id":"registry-device"}}),
    );
    let record = store.load("host").unwrap();
    assert_eq!(record.credential.as_deref(), Some("device-credential"));
    assert_eq!(record.device_id.as_deref(), Some("registry-device"));

    let second = auth.payload(&challenge(), Some("shared-token"), false).unwrap();
    assert_eq!(second["credential"], json!("device-credential"));
    assert_eq!(second["deviceId"], json!("registry-device"));
    assert!(second.get("pairingCode").is_none());
    assert!(second.get("token").is_none());
}

#[test]
fn a_mismatched_pairing_fingerprint_is_refused_before_signing() {
    let store = Arc::new(MemoryDeviceStore::new());
    let pairing = Pairing {
        code: "pair-secret".into(),
        host_id: "host".into(),
        fingerprint: "wrong".into(),
    };
    let auth = DeviceAuth::with_pairing(store, pairing);
    assert_eq!(
        auth.payload(&challenge(), Some("token"), false),
        Err(DeviceAuthError::HostKeyChanged)
    );
}

#[test]
fn a_legacy_token_enrolls_once_then_the_credential_is_the_secret() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    let first = auth.payload(&challenge(), Some("legacy-token"), false).unwrap();
    assert_eq!(first["token"], json!("legacy-token"));
    assert!(first.get("credential").is_none());
    auth.enrolled(
        "host",
        &json!({"credential":"rotated-credential","device":{"id":"d1"}}),
    );
    let second = auth.payload(&challenge(), Some("legacy-token"), false).unwrap();
    assert_eq!(second["credential"], json!("rotated-credential"));
    assert!(second.get("token").is_none());
}

#[test]
fn alternate_routes_never_receive_the_shared_token() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store);
    assert_eq!(
        auth.payload(&challenge(), Some("shared-token"), true),
        Err(DeviceAuthError::CredentialRequired)
    );
}

#[test]
fn an_enrolled_alternate_route_signs_with_its_credential_not_the_token() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    auth.payload(&challenge(), Some("shared-token"), false).unwrap();
    auth.enrolled("host", &json!({"credential":"credential","device":{"id":"d1"}}));
    let payload = auth.payload(&challenge(), Some("shared-token"), true).unwrap();
    assert_eq!(payload["credential"], json!("credential"));
    assert!(payload.get("token").is_none());
}

#[test]
fn a_changed_pinned_host_key_is_refused() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store);
    auth.payload(&challenge(), Some("token"), false).unwrap();
    let mut changed = challenge();
    changed.public_spki = generate_device_key().unwrap().public_spki;
    assert_eq!(
        auth.payload(&changed, Some("token"), false),
        Err(DeviceAuthError::HostKeyChanged)
    );
}

#[test]
fn pairing_fragment_parsing_consumes_complete_pairing_urls_only() {
    let parsed = pairing_from_fragment("pair=code%20one&host=host&key=finger print")
        .unwrap()
        .unwrap();
    assert_eq!(parsed.code, "code one");
    assert_eq!(parsed.host_id, "host");
    assert_eq!(parsed.fingerprint, "finger print");
    assert!(pairing_from_fragment("token=abc").unwrap().is_none());
    assert!(pairing_from_fragment("pair=code&host=host").is_err());
}

#[test]
fn terminal_refusals_clear_the_credential_but_transport_states_do_not() {
    for code in [
        "DEVICE_REVOKED",
        "AUTH_REVOKED",
        "DEVICE_REJECTED",
        "AUTH_NOT_APPROVED",
        "AUTH_WRONG_KEY",
        "AUTH_UNKNOWN_CREDENTIAL",
    ] {
        let store = Arc::new(MemoryDeviceStore::new());
        let auth = DeviceAuth::new(store.clone());
        auth.payload(&challenge(), Some("token"), false).unwrap();
        auth.enrolled("host", &json!({"credential":"credential","device":{"id":"d1"}}));
        assert!(store.load("host").is_some());
        auth.refused("host", code);
        assert!(store.load("host").is_none(), "{code} clears trust");
    }

    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    auth.payload(&challenge(), Some("token"), false).unwrap();
    auth.enrolled("host", &json!({"credential":"credential","device":{"id":"d1"}}));
    auth.refused("host", "DEVICE_PENDING");
    assert!(store.load("host").is_some());
}

#[test]
fn secrets_are_redacted_from_debug_output() {
    let record = DeviceKeyRecord {
        private_pkcs8: "private-value".into(),
        public_spki: "public".into(),
        host_public_spki: None,
        credential: Some("credential".into()),
        device_id: Some("device".into()),
    };
    let debug = format!("{record:?}");
    assert!(!debug.contains("private-value"));
    assert!(!debug.contains("credential\""));
    assert!(debug.contains("<redacted>"));
}

struct FailingDeviceStore;

impl DeviceCredentialStore for FailingDeviceStore {
    fn load(&self, _host_id: &str) -> Option<DeviceKeyRecord> {
        None
    }

    fn save(&self, _host_id: &str, _record: &DeviceKeyRecord) {}

    fn try_save(&self, _host_id: &str, _record: &DeviceKeyRecord) -> Result<(), String> {
        Err("disk full".into())
    }

    fn clear(&self, _host_id: &str) {}
}

#[test]
fn ensure_key_record_propagates_store_failure_and_does_not_cache_unpersisted_key() {
    let auth = DeviceAuth::new(Arc::new(FailingDeviceStore));
    let err = auth
        .ensure_key_record("host", Some(PUBLIC_SPKI))
        .expect_err("write failure must surface");
    assert_eq!(err, DeviceAuthError::StorageFailed("disk full".into()));
    assert!(!auth.restore("host"));
    assert!(!auth.has_credential("host"));
    assert!(auth.records().is_empty(), "unpersisted key must not be cached");
}

/// Writes fail while `failing` is set; successful writes are kept.
#[derive(Default)]
struct FlakyDeviceStore {
    failing: std::sync::atomic::AtomicBool,
    saved: Mutex<BTreeMap<String, DeviceKeyRecord>>,
    writes: std::sync::atomic::AtomicUsize,
}

impl DeviceCredentialStore for FlakyDeviceStore {
    fn load(&self, host_id: &str) -> Option<DeviceKeyRecord> {
        self.saved.lock().unwrap().get(host_id).cloned()
    }

    fn save(&self, host_id: &str, record: &DeviceKeyRecord) {
        let _ = self.try_save(host_id, record);
    }

    fn try_save(&self, host_id: &str, record: &DeviceKeyRecord) -> Result<(), String> {
        self.writes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("transaction aborted".into());
        }
        self.saved.lock().unwrap().insert(host_id.to_owned(), record.clone());
        Ok(())
    }

    fn clear(&self, host_id: &str) {
        self.saved.lock().unwrap().remove(host_id);
    }
}

#[test]
fn a_failed_enrollment_write_is_retried_on_the_next_handshake() {
    use std::sync::atomic::Ordering;
    let store = Arc::new(FlakyDeviceStore::default());
    let auth = DeviceAuth::new(store.clone());
    auth.ensure_key_record("host", Some(PUBLIC_SPKI)).unwrap();
    auth.set_connect_grant("host", Some("grant-jwt".into()));

    store.failing.store(true, Ordering::SeqCst);
    auth.enrolled("host", &json!({"credential":"enrolled-cred","device":{"id":"dev-1"}}));
    assert_eq!(store.load("host").and_then(|r| r.credential), None);
    assert!(auth.has_credential("host"), "the issued credential stays in memory");

    store.failing.store(false, Ordering::SeqCst);
    let payload = auth.payload(&challenge(), None, true).unwrap();
    assert_eq!(payload["credential"], json!("enrolled-cred"));
    assert_eq!(
        store.load("host").and_then(|r| r.credential).as_deref(),
        Some("enrolled-cred")
    );

    let writes = store.writes.load(Ordering::SeqCst);
    auth.payload(&challenge(), None, true).unwrap();
    assert_eq!(store.writes.load(Ordering::SeqCst), writes, "saved records are not rewritten");
}

/// The browser's shape: `try_save` starts the write and returns, and IndexedDB
/// reports a refused commit later.
#[derive(Default)]
struct WriteBehindStore {
    started: Mutex<Vec<DeviceKeyRecord>>,
    refused: Mutex<std::collections::BTreeSet<String>>,
}

impl DeviceCredentialStore for WriteBehindStore {
    fn load(&self, _host_id: &str) -> Option<DeviceKeyRecord> {
        None
    }

    fn save(&self, host_id: &str, record: &DeviceKeyRecord) {
        let _ = self.try_save(host_id, record);
    }

    fn try_save(&self, _host_id: &str, record: &DeviceKeyRecord) -> Result<(), String> {
        self.started.lock().unwrap().push(record.clone());
        Ok(())
    }

    fn clear(&self, _host_id: &str) {}

    fn take_write_failure(&self, host_id: &str) -> bool {
        self.refused.lock().unwrap().remove(host_id)
    }
}

#[test]
fn a_credential_write_that_fails_to_commit_after_starting_is_retried_on_the_next_handshake() {
    let store = Arc::new(WriteBehindStore::default());
    let auth = DeviceAuth::new(store.clone());
    auth.ensure_key_record("host", Some(PUBLIC_SPKI)).unwrap();
    auth.set_connect_grant("host", Some("grant-jwt".into()));
    auth.enrolled("host", &json!({"credential":"enrolled-cred","device":{"id":"dev-1"}}));
    assert_eq!(store.started.lock().unwrap().len(), 2);

    store.refused.lock().unwrap().insert("host".into());
    auth.payload(&challenge(), None, true).unwrap();
    let started = store.started.lock().unwrap().clone();
    assert_eq!(started.len(), 3, "the refused write is started again");
    assert_eq!(started[2].credential.as_deref(), Some("enrolled-cred"));

    auth.payload(&challenge(), None, true).unwrap();
    assert_eq!(store.started.lock().unwrap().len(), 3, "a committed write is not repeated");
}

#[test]
fn connect_grant_enables_alternate_route_authentication_until_enrolled() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(store.clone());
    assert!(!auth.can_authenticate_route("host"));

    let record = auth.ensure_key_record("host", Some(PUBLIC_SPKI)).unwrap();
    assert!(!record.public_spki.is_empty());
    assert!(!auth.can_authenticate_route("host"));

    auth.set_connect_grant("host", Some("grant-jwt".into()));
    assert!(auth.has_connect_grant("host"));
    assert!(auth.can_authenticate_route("host"));

    let payload = auth.payload(&challenge(), None, true).unwrap();
    assert_eq!(payload["connectGrant"], json!("grant-jwt"));
    assert_eq!(payload["publicSpki"], json!(record.public_spki));

    auth.enrolled(
        "host",
        &json!({"credential":"enrolled-cred","device":{"id":"dev-connect"}}),
    );
    assert!(!auth.has_connect_grant("host"));
    assert!(auth.can_authenticate_route("host"));
    assert_eq!(
        store.load("host").and_then(|r| r.credential),
        Some("enrolled-cred".into())
    );
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::super::native_file::{self, FileDeviceStore};
    use super::*;

    #[test]
    fn native_records_live_in_an_owner_only_file_and_can_be_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileDeviceStore::new(dir.path());
        let record = generate_device_key().unwrap();
        store.save("host", &record);
        assert_eq!(store.load("host"), Some(record));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(store.file()).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        store.clear("host");
        assert_eq!(store.load("host"), None);
    }

    #[test]
    fn saved_hosts_and_credentials_share_client_json_without_losing_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("remote").join("client.json");
        let record = generate_device_key().unwrap();
        native_file::save_credential(&file, "host", &record);
        let mut hosts = model::remote::SavedHosts::default();
        hosts
            .upsert_host(
                &troupe_protocol::ws::AuthHost {
                    id: "host".into(),
                    display_name: "Host".into(),
                    public_spki: "spki".into(),
                    generation: 1,
                },
                &[troupe_protocol::ws::Route {
                    url: "http://192.168.1.20:8080".into(),
                    kind: troupe_protocol::ws::RouteKind::Lan,
                    source: troupe_protocol::ws::RouteSource::Advertised,
                }],
                1_000,
            )
            .unwrap();
        native_file::save_hosts(&file, &hosts);
        assert_eq!(native_file::load_credential(&file, "host"), Some(record.clone()));
        assert_eq!(native_file::load_hosts(&file), hosts);
        native_file::save_credential(&file, "host", &record);
        assert_eq!(native_file::load_hosts(&file), hosts);
    }

    #[test]
    fn device_auth_clear_removes_only_target_host_credential() {
        let store = Arc::new(MemoryDeviceStore::new());
        let mut alpha = generate_device_key().unwrap();
        alpha.credential = Some("cred-alpha".into());
        let mut beta = generate_device_key().unwrap();
        beta.credential = Some("cred-beta".into());
        store.save("host-alpha", &alpha);
        store.save("host-beta", &beta);

        let auth = DeviceAuth::new(store.clone());
        assert!(auth.restore("host-alpha"));
        assert!(auth.restore("host-beta"));

        auth.clear_host("host-alpha");
        assert!(!auth.has_credential("host-alpha"));
        assert_eq!(store.load("host-alpha"), None);
        assert!(auth.has_credential("host-beta"));
        assert_eq!(store.load("host-beta").and_then(|r| r.credential), Some("cred-beta".into()));
    }

    #[test]
    fn device_auth_try_clear_host_preserves_in_memory_credential_when_store_fails() {
        struct FailingClearStore {
            inner: MemoryDeviceStore,
        }
        impl DeviceCredentialStore for FailingClearStore {
            fn load(&self, host_id: &str) -> Option<DeviceKeyRecord> {
                self.inner.load(host_id)
            }
            fn save(&self, host_id: &str, record: &DeviceKeyRecord) {
                self.inner.save(host_id, record);
            }
            fn clear(&self, host_id: &str) {
                self.inner.clear(host_id);
            }
            fn try_clear(&self, _host_id: &str) -> Result<(), String> {
                Err("disk full".into())
            }
        }

        let store = Arc::new(FailingClearStore {
            inner: MemoryDeviceStore::new(),
        });
        let mut alpha = generate_device_key().unwrap();
        alpha.credential = Some("cred-alpha".into());
        store.save("host-alpha", &alpha);

        let auth = DeviceAuth::new(store.clone());
        assert!(auth.restore("host-alpha"));
        assert_eq!(auth.try_clear_host("host-alpha"), Err("disk full".into()));
        assert!(auth.has_credential("host-alpha"));
        assert_eq!(store.load("host-alpha").and_then(|r| r.credential), Some("cred-alpha".into()));
    }
}

#[test]
fn an_expired_connect_grant_counts_as_absent_so_a_retry_mints_again() {
    let auth = DeviceAuth::new(Arc::new(MemoryDeviceStore::new()));
    auth.set_connect_grant_until("host-1", Some("grant-1".into()), Some(1_000));
    assert!(auth.has_connect_grant_at("host-1", 999));
    assert!(!auth.has_connect_grant_at("host-1", 1_000), "past expiresAtMs the grant is gone");
    assert!(!auth.has_connect_grant_at("host-1", 0), "and it was dropped, not just hidden");

    auth.set_connect_grant("host-2", Some("grant-2".into()));
    assert!(auth.has_connect_grant_at("host-2", u64::MAX), "a grant without an expiry stays");
}

#[test]
fn cancelling_device_auth_for_a_host_drops_its_connect_grant_only() {
    let auth = DeviceAuth::new(Arc::new(MemoryDeviceStore::new()));
    auth.set_connect_grant("host-1", Some("grant-1".into()));
    auth.set_connect_grant("host-2", Some("grant-2".into()));
    auth.clear_host("host-1");
    assert!(!auth.has_connect_grant("host-1"), "the grant was bound to the cleared key");
    assert!(auth.has_connect_grant("host-2"));
}

#[test]
fn only_an_enrolling_payload_waits_for_the_browser_key_commit() {
    assert!(!enrolls_new_key(&json!({"credential": "c", "publicSpki": "k"})));
    assert!(!enrolls_new_key(&json!({"credential": "c", "token": "t"})), "a credential wins");
    assert!(enrolls_new_key(&json!({"pairingCode": "p"})));
    assert!(enrolls_new_key(&json!({"connectGrant": "g"})));
    assert!(enrolls_new_key(&json!({"token": "t"})));
    assert!(!enrolls_new_key(&json!({"publicSpki": "k"})));
}

#[test]
fn a_stored_credential_counts_only_for_the_host_it_was_enrolled_with() {
    let store = Arc::new(MemoryDeviceStore::new());
    let auth = DeviceAuth::new(Arc::clone(&store) as Arc<dyn DeviceCredentialStore>);
    assert!(!auth.has_stored_credential_for("this-host"));
    store.save(
        "other-host",
        &DeviceKeyRecord {
            private_pkcs8: "other-private-key".into(),
            public_spki: "other-public-spki".into(),
            host_public_spki: None,
            credential: Some("other-host-credential".into()),
            device_id: Some("other-device-id".into()),
        },
    );
    assert!(
        !auth.has_stored_credential_for("this-host"),
        "a credential for another host cannot sign this host's challenge"
    );
    assert!(auth.has_stored_credential_for("other-host"));
    // A key with no enrolled credential yet is not a credential.
    store.save(
        "this-host",
        &DeviceKeyRecord {
            private_pkcs8: "this-private-key".into(),
            public_spki: "this-public-spki".into(),
            host_public_spki: None,
            credential: None,
            device_id: None,
        },
    );
    assert!(!auth.has_stored_credential_for("this-host"));
}

/// Someone may link `client.json` elsewhere, such as into a synced folder. A link made while a save is on its way must not
/// be replaced by the new file, and what it leads to is not written either (#2617).
#[cfg(unix)]
#[test]
fn a_link_made_at_the_client_file_during_a_save_is_kept() {
    let dir = std::env::temp_dir().join(format!("troupe-client-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, elsewhere) = (dir.join("client.json"), dir.join("elsewhere"));
    std::fs::write(&elsewhere, b"untouched").unwrap();
    // The file was read, and is about to be written.
    let saved = native_file::update(&file, |_| std::os::unix::fs::symlink(&elsewhere, &file).unwrap());
    let kept = std::fs::symlink_metadata(&file).unwrap().file_type().is_symlink();
    let bytes = std::fs::read(&elsewhere).unwrap();
    let left = std::fs::read_dir(&dir).unwrap().count();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(saved.is_err(), "the save says that it failed");
    assert!(kept, "the link is still there");
    assert_eq!(bytes, b"untouched");
    assert_eq!(left, 2, "and no half-written file is left behind");
}
