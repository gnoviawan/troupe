//! Device keys, signed v2 challenge payloads and their per-host stores.
//!
//! The record's private key and credential are secrets. They never appear in
//! `Debug`; the native store keeps them in the owner-only remote client file.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use troupe_protocol::ws::AuthChallenge;

const SPKI_PREFIX: &[u8] = &[
    48, 89, 48, 19, 6, 7, 42, 134, 72, 206, 61, 2, 1, 6, 8, 42, 134, 72, 206, 61, 3,
    1, 7, 3, 66, 0,
];

/// The secret and public parts of one device's key on one host.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceKeyRecord {
    /// PKCS#8, unpadded base64url. Never printed.
    pub private_pkcs8: String,
    /// SPKI DER, unpadded base64url.
    pub public_spki: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_public_spki: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    /// The server-assigned registry id, returned at enrollment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

impl std::fmt::Debug for DeviceKeyRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceKeyRecord")
            .field("private_pkcs8", &"<redacted>")
            .field("public_spki", &self.public_spki)
            .field("host_public_spki", &self.host_public_spki)
            .field("credential", &self.credential.as_ref().map(|_| "<redacted>"))
            .field("device_id", &self.device_id)
            .finish()
    }
}

/// A pairing URL fragment's secret and pinned host fingerprint.
#[derive(Clone, PartialEq, Eq)]
pub struct Pairing {
    pub code: String,
    pub host_id: String,
    pub fingerprint: String,
}

impl std::fmt::Debug for Pairing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pairing")
            .field("code", &"<redacted>")
            .field("host_id", &self.host_id)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

/// The marker stored instead of PKCS#8 when the browser holds a non-extractable
/// WebCrypto key. It is not key material and can never be exported by ring.
pub const WEBCRYPTO_PRIVATE_KEY: &str = "webcrypto-non-extractable";
/// The transport backend replaces this placeholder before an authenticate frame
/// may leave a browser socket.
pub const WEBCRYPTO_SIGNATURE_PENDING: &str = "webcrypto-signature-pending";

/// Persistence the platform supplies. Native is synchronous; the browser
/// implementation keeps a loaded memory copy synchronous and writes through.
pub trait DeviceCredentialStore: Send + Sync {
    fn load(&self, host_id: &str) -> Option<DeviceKeyRecord>;
    fn save(&self, host_id: &str, record: &DeviceKeyRecord);
    fn clear(&self, host_id: &str);

    /// Whether records carry a non-extractable platform key rather than PKCS#8.
    fn external_signing(&self) -> bool {
        false
    }

    /// True when at least one host has a persisted enrolled credential.
    fn has_any_credential(&self) -> bool {
        false
    }
}

/// A memory store, used by tests and as the browser cache's write-through copy.
#[derive(Default)]
pub struct MemoryDeviceStore {
    records: Mutex<BTreeMap<String, DeviceKeyRecord>>,
}

impl MemoryDeviceStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn records(&self) -> BTreeMap<String, DeviceKeyRecord> {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn install(&self, host_id: &str, record: DeviceKeyRecord) {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(host_id.to_owned(), record);
    }
}

impl DeviceCredentialStore for MemoryDeviceStore {
    fn load(&self, host_id: &str) -> Option<DeviceKeyRecord> {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(host_id)
            .cloned()
    }

    fn save(&self, host_id: &str, record: &DeviceKeyRecord) {
        self.install(host_id, record.clone());
    }

    fn clear(&self, host_id: &str) {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(host_id);
    }

    fn has_any_credential(&self) -> bool {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .any(|record| record.credential.is_some())
    }
}


/// Whether this browser context may hold a device key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceSecurityState {
    #[default]
    Ready,
    /// WebCrypto and IndexedDB are unavailable outside a secure browser context;
    /// the client keeps legacy bearer-token behavior in this state.
    SecureContextRequired,
}

/// Why a signed payload could not be produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceAuthError {
    HostKeyChanged,
    CredentialRequired,
    CryptoUnavailable,
}

struct Inner {
    store: Arc<dyn DeviceCredentialStore>,
    pairing: Mutex<Option<Pairing>>,
    connect_grants: Mutex<BTreeMap<String, String>>,
    records: Mutex<BTreeMap<String, DeviceKeyRecord>>,
}

/// The credential layer shared by the main socket and every route probe. Its
/// methods are synchronous to the transport machines; platform stores hide
/// their asynchronous write-behind inside this boundary.
#[derive(Clone)]
pub struct DeviceAuth {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for DeviceAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeviceAuth(..)")
    }
}

impl PartialEq for DeviceAuth {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for DeviceAuth {}

/// The platform name sent at sign-in. A wasm build reports an empty OS, and the host
/// refuses a blank platform field.
fn device_platform() -> &'static str {
    platform_label(std::env::consts::OS)
}

fn platform_label(os: &str) -> &str {
    if os.is_empty() { "web" } else { os }
}

impl DeviceAuth {
    #[must_use]
    pub fn new(store: Arc<dyn DeviceCredentialStore>) -> Self {
        Self {
            inner: Arc::new(Inner {
                store,
                pairing: Mutex::new(None),
                connect_grants: Mutex::new(BTreeMap::new()),
                records: Mutex::new(BTreeMap::new()),
            }),
        }
    }

    #[must_use]
    pub fn with_pairing(store: Arc<dyn DeviceCredentialStore>, pairing: Pairing) -> Self {
        let auth = Self::new(store);
        *auth.inner.pairing.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some(pairing);
        auth
    }

    /// Stashes or clears a short-lived Troupe Connect account enrollment grant for `host_id`.
    pub fn set_connect_grant(&self, host_id: &str, grant: Option<String>) {
        let mut grants = self
            .inner
            .connect_grants
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match grant {
            Some(token) if !token.is_empty() => {
                grants.insert(host_id.to_owned(), token);
            }
            _ => {
                grants.remove(host_id);
            }
        }
    }

    /// Ensures a persisted P-256 `DeviceKeyRecord` exists for `host_id` so the
    /// caller can bind a DPoP proof (`POST /v1/grants`) to the exact device key.
    pub fn ensure_key_record(
        &self,
        host_id: &str,
        pinned_host_spki: Option<&str>,
    ) -> Result<DeviceKeyRecord, DeviceAuthError> {
        let _ = self.restore(host_id);
        if let Some(mut existing) = self.record(host_id) {
            if let Some(spki) = pinned_host_spki {
                if existing
                    .host_public_spki
                    .as_deref()
                    .is_some_and(|saved| saved != spki)
                {
                    return Err(DeviceAuthError::HostKeyChanged);
                }
                if existing.host_public_spki.is_none() {
                    existing.host_public_spki = Some(spki.to_owned());
                    self.inner.store.save(host_id, &existing);
                    self.cache(host_id, existing.clone());
                }
            }
            return Ok(existing);
        }
        let mut record = self.generate_key()?;
        record.host_public_spki = pinned_host_spki.map(str::to_owned);
        self.inner.store.save(host_id, &record);
        self.cache(host_id, record.clone());
        Ok(record)
    }

    /// Load a host record into memory. True means it carries an enrolled credential.
    #[must_use]
    pub fn restore(&self, host_id: &str) -> bool {
        if self.record(host_id).is_none()
            && let Some(record) = self.inner.store.load(host_id)
        {
            self.cache(host_id, record);
        }
        self.has_credential(host_id)
    }

    #[must_use]
    pub fn has_credential(&self, host_id: &str) -> bool {
        self.record(host_id).is_some_and(|record| record.credential.is_some())
    }

    /// True while a one-time pairing secret from the landing URL has not been
    /// redeemed or cleared yet.
    #[must_use]
    pub fn has_pairing(&self) -> bool {
        self.inner
            .pairing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    /// True when this client already holds a persisted enrolled credential for
    /// at least one host (so reload can authenticate over WebSocket without a
    /// shared bearer token).
    #[must_use]
    pub fn has_stored_credential(&self) -> bool {
        self.records()
            .values()
            .any(|record| record.credential.is_some())
            || self.inner.store.has_any_credential()
    }

    fn generate_key(&self) -> Result<DeviceKeyRecord, DeviceAuthError> {
        if !self.inner.store.external_signing() {
            return generate_device_key();
        }
        #[cfg(target_arch = "wasm32")]
        {
            return crate::browser_device::generate_device_key();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Err(DeviceAuthError::CryptoUnavailable)
        }
    }

    /// The credential payload for one pinned challenge. `alternate` refuses to
    /// fall back to the shared bearer token: that token must never leave for
    /// another route.
    pub fn payload(
        &self,
        challenge: &AuthChallenge,
        token: Option<&str>,
        alternate: bool,
    ) -> Result<Value, DeviceAuthError> {
        if challenge.version != 2 {
            return Err(DeviceAuthError::CryptoUnavailable);
        }
        let pairing = self
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let connect_grant = self
            .inner
            .connect_grants
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&challenge.host_id)
            .cloned();
        if let Some(pairing) = &pairing {
            let fingerprint = host_fingerprint(&challenge.public_spki)
                .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
            if pairing.host_id != challenge.host_id || pairing.fingerprint != fingerprint {
                return Err(DeviceAuthError::HostKeyChanged);
            }
        }
        let mut record = match self.record(&challenge.host_id) {
            Some(record) => record,
            None => {
                if alternate && connect_grant.is_none() {
                    return Err(DeviceAuthError::CredentialRequired);
                }
                let mut record = self.generate_key()?;
                record.host_public_spki = Some(challenge.public_spki.clone());
                self.inner.store.save(&challenge.host_id, &record);
                self.cache(&challenge.host_id, record.clone());
                record
            }
        };
        if record
            .host_public_spki
            .as_ref()
            .is_some_and(|key| *key != challenge.public_spki)
        {
            return Err(DeviceAuthError::HostKeyChanged);
        }
        if record.host_public_spki.is_none() {
            record.host_public_spki = Some(challenge.public_spki.clone());
            self.inner.store.save(&challenge.host_id, &record);
            self.cache(&challenge.host_id, record.clone());
        }
        let secret = record
            .credential
            .clone()
            .or_else(|| pairing.as_ref().map(|p| p.code.clone()))
            .or_else(|| connect_grant.clone())
            .or_else(|| (!alternate).then(|| token.map(str::to_owned)).flatten());
        let Some(secret) = secret else {
            return Err(DeviceAuthError::CredentialRequired);
        };
        let signature = sign_device_challenge(&record, challenge, &secret)?;
        let mut payload = serde_json::json!({
            "version": 2,
            "publicSpki": record.public_spki,
            "signature": signature,
            "name": "Rune",
            // wasm32-unknown-unknown reports an empty OS. The host rejects a blank platform.
            "platform": device_platform(),
        });
        if record.credential.is_some()
            && let Some(device_id) = &record.device_id
        {
            payload["deviceId"] = Value::String(device_id.clone());
        }
        if record.credential.is_some() {
            payload["credential"] = Value::String(secret);
        } else if pairing.is_some() {
            payload["pairingCode"] = Value::String(secret);
        } else if connect_grant.is_some() {
            payload["connectGrant"] = Value::String(secret);
        } else {
            payload["token"] = Value::String(secret);
        }
        Ok(payload)
    }

    /// Persist the server-assigned credential and registry device id from an
    /// enrollment or credential authentication reply.
    pub fn enrolled(&self, host_id: &str, reply: &Value) {
        let Some(mut record) = self.record(host_id) else {
            return;
        };
        let mut changed = false;
        if let Some(id) = reply
            .get("device")
            .and_then(|device| device.get("id"))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            record.device_id = Some(id.to_owned());
            changed = true;
        }
        if let Some(credential) = reply
            .get("credential")
            .and_then(Value::as_str)
            .filter(|credential| !credential.is_empty())
        {
            record.credential = Some(credential.to_owned());
            *self
                .inner
                .pairing
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
            self.inner
                .connect_grants
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(host_id);
            changed = true;
        }
        if changed {
            self.inner.store.save(host_id, &record);
            self.cache(host_id, record);
        }
    }

    /// Clear trust when the host proves the credential can never authenticate again.
    pub fn refused(&self, host_id: &str, code: &str) {
        if !matches!(device_refusal_kind(code), Some(RefusalKind::Revoked | RefusalKind::Rejected | RefusalKind::RePair)) {
            return;
        }
        self.clear_host(host_id);
    }

    /// True when the in-memory pairing secret was minted for another host or host key
    /// than `challenge`: the pairing fragment, not this host's saved trust, is the mismatch.
    #[must_use]
    pub fn pairing_mismatches(&self, challenge: &AuthChallenge) -> bool {
        let pairing = self
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        pairing.is_some_and(|pairing| {
            pairing.host_id != challenge.host_id
                || host_fingerprint(&challenge.public_spki).map_or(true, |fp| fp != pairing.fingerprint)
        })
    }

    /// Forget the stored credential and any in-memory pairing secret for `host_id`.
    pub fn clear_host(&self, host_id: &str) {
        self.inner.store.clear(host_id);
        self.records().remove(host_id);
        let mut pairing = self
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pairing.as_ref().is_some_and(|p| p.host_id == host_id) {
            *pairing = None;
        }
    }

    /// Forget any in-memory one-time pairing secret without touching stored
    /// credentials for any host.
    pub fn clear_pending_pairing(&self) {
        *self
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    /// A route payload factory for this host. It never captures the shared token.
    pub fn route_payload_factory(
        &self,
        client_instance_id: String,
        install_device_id: String,
    ) -> impl Fn(&AuthChallenge) -> Result<Value, String> + Send + Sync + 'static {
        let auth = self.clone();
        move |challenge| {
            let mut payload = auth
                .payload(challenge, None, true)
                .map_err(|error| format!("route device authentication unavailable: {error:?}"))?;
            payload["protocolVersion"] = Value::from(troupe_protocol::version::WS_PROTOCOL_VERSION);
            payload["clientInstanceId"] = Value::from(client_instance_id.clone());
            if payload.get("deviceId").is_none() {
                payload["deviceId"] = Value::from(install_device_id.clone());
            }
            Ok(payload)
        }
    }

    fn record(&self, host_id: &str) -> Option<DeviceKeyRecord> {
        self.records()
            .get(host_id)
            .cloned()
    }

    fn cache(&self, host_id: &str, record: DeviceKeyRecord) {
        self.records().insert(host_id.to_owned(), record);
    }

    fn records(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, DeviceKeyRecord>> {
        self.inner
            .records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalKind {
    Revoked,
    Rejected,
    RePair,
    Pending,
}

/// Classify trust refusals without trusting display text.
#[must_use]
pub fn device_refusal_kind(code: &str) -> Option<RefusalKind> {
    match code {
        "DEVICE_REVOKED" | "AUTH_REVOKED" => Some(RefusalKind::Revoked),
        "DEVICE_REJECTED" | "AUTH_NOT_APPROVED" => Some(RefusalKind::Rejected),
        "AUTH_WRONG_KEY"
        | "AUTH_UNKNOWN_CREDENTIAL"
        | "PAIRING_EXPIRED"
        | "PAIRING_INVALID"
        | "PAIRING_CONSUMED" => Some(RefusalKind::RePair),
        "DEVICE_PENDING" => Some(RefusalKind::Pending),
        _ => None,
    }
}

/// Generate a P-256 key and return its PKCS#8 and SPKI encodings as base64url.
pub fn generate_device_key() -> Result<DeviceKeyRecord, DeviceAuthError> {
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    let pair = EcdsaKeyPair::from_pkcs8(
        &ECDSA_P256_SHA256_FIXED_SIGNING,
        pkcs8.as_ref(),
        &rng,
    )
    .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    let mut spki = Vec::with_capacity(91);
    spki.extend_from_slice(SPKI_PREFIX);
    spki.extend_from_slice(pair.public_key().as_ref());
    Ok(DeviceKeyRecord {
        private_pkcs8: B64.encode(pkcs8.as_ref()),
        public_spki: B64.encode(spki),
        host_public_spki: None,
        credential: None,
        device_id: None,
    })
}

/// The byte-exact v2 transcript: digests are SHA-256 of the secret and SPKI
/// strings, unpadded base64url.
#[must_use]
pub fn transcript(challenge: &AuthChallenge, secret: &str, public_spki: &str) -> String {
    let version = if challenge.carrier == "http" {
        "troupe-http-auth-v1"
    } else {
        "troupe-auth-v2"
    };
    format!(
        "{version}\n{}\n{}\n{}\n{}\n{}",
        challenge.host_id,
        challenge.carrier,
        challenge.nonce,
        B64.encode(digest(&SHA256, secret.as_bytes())),
        B64.encode(digest(&SHA256, public_spki.as_bytes()))
    )
}

/// Sign a challenge transcript, returning the 64-byte IEEE-P1363 signature as base64url.
pub fn sign_device_challenge(
    record: &DeviceKeyRecord,
    challenge: &AuthChallenge,
    secret: &str,
) -> Result<String, DeviceAuthError> {
    if record
        .host_public_spki
        .as_ref()
        .is_some_and(|key| *key != challenge.public_spki)
    {
        return Err(DeviceAuthError::HostKeyChanged);
    }
    if record.private_pkcs8 == WEBCRYPTO_PRIVATE_KEY {
        return Ok(WEBCRYPTO_SIGNATURE_PENDING.to_owned());
    }
    let pkcs8 = B64
        .decode(&record.private_pkcs8)
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    let rng = SystemRandom::new();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8, &rng)
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    let text = transcript(challenge, secret, &record.public_spki);
    let signature = pair
        .sign(&rng, text.as_bytes())
        .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
    if signature.as_ref().len() != 64 {
        return Err(DeviceAuthError::CryptoUnavailable);
    }
    Ok(B64.encode(signature.as_ref()))
}

/// SHA-256 of the host SPKI DER, truncated to 16 bytes and base64url encoded.
pub fn host_fingerprint(public_spki: &str) -> Result<String, ()> {
    let der = B64.decode(public_spki).map_err(|_| ())?;
    let digest = digest(&SHA256, &der);
    Ok(B64.encode(&digest.as_ref()[..16]))
}

/// Parse `pair=<code>&host=<id>&key=<fingerprint>` from a pairing URL fragment.
pub fn pairing_from_fragment(fragment: &str) -> Result<Option<Pairing>, String> {
    let fragment = fragment.strip_prefix('#').unwrap_or(fragment);
    if fragment.is_empty() {
        return Ok(None);
    }
    let mut code = None;
    let mut host = None;
    let mut key = None;
    for part in fragment.split('&') {
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        let value = percent_decode(value)?;
        match name {
            "pair" => code = Some(value),
            "host" => host = Some(value),
            "key" => key = Some(value),
            _ => {}
        }
    }
    if code.is_none() && host.is_none() && key.is_none() {
        return Ok(None);
    }
    match (code, host, key) {
        (Some(code), Some(host_id), Some(fingerprint))
            if !code.is_empty() && !host_id.is_empty() && !fingerprint.is_empty() =>
        {
            Ok(Some(Pairing {
                code,
                host_id,
                fingerprint,
            }))
        }
        _ => Err("Invalid pairing fragment".to_owned()),
    }
}

fn percent_decode(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            if at + 2 >= bytes.len() {
                return Err("Invalid pairing fragment".to_owned());
            }
            let hex = std::str::from_utf8(&bytes[at + 1..at + 3])
                .map_err(|_| "Invalid pairing fragment".to_owned())?;
            out.push(
                u8::from_str_radix(hex, 16).map_err(|_| "Invalid pairing fragment".to_owned())?,
            );
            at += 3;
        } else if bytes[at] == b'+' {
            out.push(b' ');
            at += 1;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "Invalid pairing fragment".to_owned())
}

/// The owner-only native file store and the compatible saved-host file helpers.
#[cfg(not(target_arch = "wasm32"))]
pub mod native_file {
    use std::collections::BTreeMap;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};

    use model::remote::SavedHosts;
    use serde_json::{Map, Value};

    use super::{DeviceCredentialStore, DeviceKeyRecord};

    fn file_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    /// A store rooted at Rune's config dir; its file is `<dir>/remote/client.json`.
    #[derive(Clone, Debug)]
    pub struct FileDeviceStore {
        file: PathBuf,
    }

    impl FileDeviceStore {
        #[must_use]
        pub fn new(config_dir: &Path) -> Self {
            Self {
                file: config_dir.join("remote").join("client.json"),
            }
        }

        #[must_use]
        pub fn file(&self) -> &Path {
            &self.file
        }
    }

    impl DeviceCredentialStore for FileDeviceStore {
        fn load(&self, host_id: &str) -> Option<DeviceKeyRecord> {
            load_credential(&self.file, host_id)
        }

        fn save(&self, host_id: &str, record: &DeviceKeyRecord) {
            save_credential(&self.file, host_id, record);
        }

        fn clear(&self, host_id: &str) {
            clear_credential(&self.file, host_id);
        }

        fn has_any_credential(&self) -> bool {
            credential_map(&self.file)
                .values()
                .any(|record| record.credential.is_some())
        }
    }

    fn read_root(file: &Path) -> Option<Map<String, Value>> {
        if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
            log::warn!("[remote] refusing symlinked client file {}", file.display());
            return None;
        }
        let data = match fs::read(file) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Map::new()),
            Err(e) => {
                log::warn!("[remote] could not read {}: {e}", file.display());
                return None;
            }
        };
        match serde_json::from_slice::<Value>(&data) {
            Ok(Value::Object(root)) => Some(root),
            _ => {
                log::warn!("[remote] ignoring unreadable client file {}", file.display());
                None
            }
        }
    }

    fn write_root(file: &Path, root: &Map<String, Value>) -> std::io::Result<()> {
        let Some(dir) = file.parent() else {
            return Err(std::io::Error::other("client file has no parent"));
        };
        fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = dir.join(format!(
            ".client-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let mut created = false;
        let write = (|| -> std::io::Result<()> {
            if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(std::io::Error::other("client target is a symlink"));
            }
            let mut options = OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            #[cfg(not(windows))]
            let mut out = options.open(&tmp)?;
            #[cfg(windows)]
            let mut out = crate::device_windows::create(&tmp)?;
            created = true;
            out.write_all(
                &serde_json::to_vec(&Value::Object(root.clone()))
                    .map_err(|e| std::io::Error::other(e.to_string()))?,
            )?;
            out.sync_all()?;
            drop(out);
            // The sync is the slow part. A symlink at the target stays in place.
            if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(std::io::Error::other("client target is a symlink"));
            }
            fs::rename(&tmp, file)?;
            #[cfg(unix)]
            fs::File::open(dir)?.sync_all()?;
            Ok(())
        })();
        if write.is_err() && created {
            let _ = fs::remove_file(&tmp);
        }
        write
    }

    fn update(file: &Path, mutate: impl FnOnce(&mut Map<String, Value>)) -> std::io::Result<()> {
        let _guard = file_lock().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(mut root) = read_root(file) else {
            return Err(std::io::Error::other("client file is unreadable"));
        };
        mutate(&mut root);
        write_root(file, &root)
    }

    /// Saved hosts are the file's original top-level shape. Credential keys live beside
    /// that shape in `credentials`; old readers ignore the unknown field.
    pub fn load_hosts(file: &Path) -> SavedHosts {
        let Some(root) = read_root(file) else {
            return SavedHosts::default();
        };
        serde_json::from_value(Value::Object(root)).unwrap_or_default()
    }

    pub fn save_hosts(file: &Path, hosts: &SavedHosts) {
        let encoded = match serde_json::to_value(hosts) {
            Ok(value) => value,
            Err(_) => return,
        };
        if let Err(e) = update(file, |root| {
            if let Value::Object(fields) = encoded {
                for (key, value) in fields {
                    root.insert(key, value);
                }
            }
        }) {
            log::warn!("[remote] could not write {}: {e}", file.display());
        }
    }

    pub fn load_credential(file: &Path, host_id: &str) -> Option<DeviceKeyRecord> {
        let root = read_root(file)?;
        root.get("credentials")?
            .get(host_id)
            .cloned()
            .and_then(|record| serde_json::from_value(record).ok())
    }

    pub fn save_credential(file: &Path, host_id: &str, record: &DeviceKeyRecord) {
        let encoded = match serde_json::to_value(record) {
            Ok(value) => value,
            Err(_) => return,
        };
        if let Err(e) = update(file, |root| {
            root.entry("credentials".to_owned())
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()
                .map(|credentials| credentials.insert(host_id.to_owned(), encoded));
            root.insert("version".to_owned(), Value::from(1));
        }) {
            log::warn!("[remote] could not write {}: {e}", file.display());
        }
    }

    pub fn clear_credential(file: &Path, host_id: &str) {
        if let Err(e) = update(file, |root| {
            if let Some(credentials) = root
                .get_mut("credentials")
                .and_then(Value::as_object_mut)
            {
                credentials.remove(host_id);
            }
        }) {
            log::warn!("[remote] could not write {}: {e}", file.display());
        }
    }

    #[must_use]
    pub fn credential_map(file: &Path) -> BTreeMap<String, DeviceKeyRecord> {
        let Some(root) = read_root(file) else {
            return BTreeMap::new();
        };
        root.get("credentials")
            .and_then(Value::as_object)
            .map(|credentials| {
                credentials
                    .iter()
                    .filter_map(|(host, value)| {
                        serde_json::from_value(value.clone())
                            .ok()
                            .map(|record| (host.clone(), record))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "device_tests.rs"]
mod tests;
