//! Device keys, signed v2 challenge payloads and their per-host stores.
//!
//! The record's private key and credential are secrets. They never appear in
//! `Debug`; the native store keeps them in the owner-only remote client file.

use std::collections::{BTreeMap, BTreeSet};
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

    /// Persist `record` and surface write failures to callers that must not
    /// continue with an unpersisted device key.
    fn try_save(&self, host_id: &str, record: &DeviceKeyRecord) -> Result<(), String> {
        self.save(host_id, record);
        Ok(())
    }

    /// Durable clear that surfaces persistence errors so callers can keep the
    /// saved-host row for retry instead of leaving orphaned credential material.
    fn try_clear(&self, host_id: &str) -> Result<(), String> {
        self.clear(host_id);
        Ok(())
    }

    /// Clear only the store's in-memory cache after an asynchronous durable delete
    /// has already committed (used by `BrowserDeviceStore` after `clear_async`).
    fn clear_memory(&self, _host_id: &str) {}

    /// True once, after a save that `try_save` started later failed to commit
    /// (the browser's IndexedDB write). The caller retries that host's write.
    fn take_write_failure(&self, _host_id: &str) -> bool {
        false
    }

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

    fn try_save(&self, host_id: &str, record: &DeviceKeyRecord) -> Result<(), String> {
        self.install(host_id, record.clone());
        Ok(())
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
    StorageFailed(String),
}

struct Inner {
    store: Arc<dyn DeviceCredentialStore>,
    pairing: Mutex<Option<Pairing>>,
    /// The pairing came from a Troupe Connect relay link (#2840 H3): its code may
    /// authenticate the raced relay route, whose E2EE handshake proves the host key.
    relay_pairing: std::sync::atomic::AtomicBool,
    /// Troupe Connect enrollment grants by host, with when each expires (ms since epoch).
    connect_grants: Mutex<BTreeMap<String, (String, Option<u64>)>>,
    records: Mutex<BTreeMap<String, DeviceKeyRecord>>,
    /// Hosts whose cached record holds a credential the store failed to write.
    unsaved: Mutex<BTreeSet<String>>,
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

/// The name sent at sign-in, such as "Chrome on Windows" or "Rune on Windows" (build contract
/// 2026-12-18, `describeThisDevice`). The host names a device only when it enrolls, so a
/// computer's approval box shows this name.
#[must_use]
pub fn device_name() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let agent = web_sys::window().and_then(|window| window.navigator().user_agent().ok()).unwrap_or_default();
        model::this_device::describe_this_device(&agent, None)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        native_device_name(std::env::consts::OS)
    }
}

/// The desktop client's name on `os` (`std::env::consts::OS`).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn native_device_name(os: &str) -> String {
    model::this_device::describe_this_device(os, Some("Rune"))
}

impl DeviceAuth {
    #[must_use]
    pub fn new(store: Arc<dyn DeviceCredentialStore>) -> Self {
        Self {
            inner: Arc::new(Inner {
                store,
                pairing: Mutex::new(None),
                relay_pairing: std::sync::atomic::AtomicBool::new(false),
                connect_grants: Mutex::new(BTreeMap::new()),
                records: Mutex::new(BTreeMap::new()),
                unsaved: Mutex::new(BTreeSet::new()),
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

    /// [`Self::with_pairing`] for a Troupe Connect relay pairing link (#2840 H3).
    #[must_use]
    pub fn with_relay_pairing(store: Arc<dyn DeviceCredentialStore>, pairing: Pairing) -> Self {
        let auth = Self::with_pairing(store, pairing);
        auth.inner
            .relay_pairing
            .store(true, std::sync::atomic::Ordering::Relaxed);
        auth
    }

    /// True while an unspent relay pairing link targets `host_id`.
    #[must_use]
    pub fn has_relay_pairing_for(&self, host_id: &str) -> bool {
        self.inner.relay_pairing.load(std::sync::atomic::Ordering::Relaxed)
            && self
                .inner
                .pairing
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_ref()
                .is_some_and(|pairing| pairing.host_id == host_id)
    }

    /// Stashes or clears a short-lived Troupe Connect account enrollment grant for `host_id`.
    pub fn set_connect_grant(&self, host_id: &str, grant: Option<String>) {
        self.set_connect_grant_until(host_id, grant, None);
    }

    /// [`Self::set_connect_grant`] with the grant's `expiresAtMs`: past it the grant counts as
    /// absent, so a retry mints a new one instead of offering the host an expired grant.
    pub fn set_connect_grant_until(&self, host_id: &str, grant: Option<String>, expires_at_ms: Option<u64>) {
        let mut grants = self
            .inner
            .connect_grants
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match grant {
            Some(token) if !token.is_empty() => {
                grants.insert(host_id.to_owned(), (token, expires_at_ms));
            }
            _ => {
                grants.remove(host_id);
            }
        }
    }

    /// The unexpired grant for `host_id` at `now_ms`; an expired one is dropped.
    fn live_connect_grant(&self, host_id: &str, now_ms: u64) -> Option<String> {
        let mut grants = self
            .inner
            .connect_grants
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match grants.get(host_id) {
            Some((grant, expires)) if !grant.is_empty() && expires.is_none_or(|at| now_ms < at) => {
                Some(grant.clone())
            }
            Some(_) => {
                grants.remove(host_id);
                None
            }
            None => None,
        }
    }

    /// True while a fresh Troupe Connect enrollment grant is stashed for `host_id`.
    #[must_use]
    pub fn has_connect_grant(&self, host_id: &str) -> bool {
        self.has_connect_grant_at(host_id, now_ms())
    }

    /// [`Self::has_connect_grant`] at `now_ms`.
    #[must_use]
    pub fn has_connect_grant_at(&self, host_id: &str, now_ms: u64) -> bool {
        self.live_connect_grant(host_id, now_ms).is_some()
    }

    /// True when this device holds an enrolled credential, a fresh Troupe Connect grant or a
    /// relay pairing link for `host_id`.
    #[must_use]
    pub fn can_authenticate_route(&self, host_id: &str) -> bool {
        self.restore(host_id) || self.has_connect_grant(host_id) || self.has_relay_pairing_for(host_id)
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
                    self.inner
                        .store
                        .try_save(host_id, &existing)
                        .map_err(DeviceAuthError::StorageFailed)?;
                    self.cache(host_id, existing.clone());
                }
            }
            return Ok(existing);
        }
        let mut record = self.generate_key()?;
        record.host_public_spki = pinned_host_spki.map(str::to_owned);
        self.inner
            .store
            .try_save(host_id, &record)
            .map_err(DeviceAuthError::StorageFailed)?;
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

    /// The enrolled record for `host_id`, once it holds a credential: the HTTP session
    /// exchange (`crate::session`) signs its challenge with it.
    #[must_use]
    pub fn enrolled_record(&self, host_id: &str) -> Option<DeviceKeyRecord> {
        if !self.restore(host_id) {
            return None;
        }
        self.record(host_id)
    }

    /// The host key this device enrolled against for `host_id`, once it holds a
    /// credential there. The terminal relay channel pins its E2EE handshake to it.
    #[must_use]
    pub fn enrolled_host_key(&self, host_id: &str) -> Option<String> {
        if !self.restore(host_id) {
            return None;
        }
        self.record(host_id).and_then(|record| record.host_public_spki)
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

    /// True when this client holds a persisted enrolled credential for `host_id`, the host
    /// `/health` names. A credential for another host cannot sign this host's challenge.
    #[must_use]
    pub fn has_stored_credential_for(&self, host_id: &str) -> bool {
        self.restore(host_id)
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
    ///
    /// A relay pairing code (#2840 H3) never leaves through this entry point:
    /// only [`Self::relay_route_payload_factory`], whose challenge arrives inside
    /// the E2EE channel pinned to the host key, may send it. A plain socket's
    /// challenge is self-asserted, so a forged one could collect the code.
    pub fn payload(
        &self,
        challenge: &AuthChallenge,
        token: Option<&str>,
        alternate: bool,
    ) -> Result<Value, DeviceAuthError> {
        self.payload_for(challenge, token, alternate, false)
    }

    fn payload_for(
        &self,
        challenge: &AuthChallenge,
        token: Option<&str>,
        alternate: bool,
        relay_route: bool,
    ) -> Result<Value, DeviceAuthError> {
        if challenge.version != 2 {
            return Err(DeviceAuthError::CryptoUnavailable);
        }
        self.flush_unsaved(&challenge.host_id);
        let pairing = self
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let connect_grant = self.live_connect_grant(&challenge.host_id, now_ms());
        if let Some(pairing) = &pairing {
            let fingerprint = host_fingerprint(&challenge.public_spki)
                .map_err(|_| DeviceAuthError::CryptoUnavailable)?;
            if pairing.host_id != challenge.host_id || pairing.fingerprint != fingerprint {
                return Err(DeviceAuthError::HostKeyChanged);
            }
        }
        // #2844 review: the relay pairing code rides only the relay route's factory,
        // and until it is spent it is the only way to enroll: off the relay route
        // only an enrolled credential answers. A Connect grant enrolling a direct
        // route could otherwise replace the credential the relay code mints.
        let relay_code_here = relay_route && self.has_relay_pairing_for(&challenge.host_id);
        let relay_code_elsewhere = self.inner.relay_pairing.load(std::sync::atomic::Ordering::Relaxed)
            && pairing.is_some()
            && !relay_route;
        if relay_code_elsewhere
            && self
                .record(&challenge.host_id)
                .is_none_or(|record| record.credential.is_none())
        {
            return Err(DeviceAuthError::CredentialRequired);
        }
        let pairing = if relay_code_elsewhere { None } else { pairing };
        let connect_grant = if relay_code_elsewhere || relay_code_here { None } else { connect_grant };
        let mut record = match self.record(&challenge.host_id) {
            Some(record) => record,
            None => {
                if alternate && connect_grant.is_none() && !relay_code_here {
                    return Err(DeviceAuthError::CredentialRequired);
                }
                let mut record = self.generate_key()?;
                record.host_public_spki = Some(challenge.public_spki.clone());
                self.inner
                    .store
                    .try_save(&challenge.host_id, &record)
                    .map_err(DeviceAuthError::StorageFailed)?;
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
            self.inner
                .store
                .try_save(&challenge.host_id, &record)
                .map_err(DeviceAuthError::StorageFailed)?;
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
            "name": device_name(),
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
            self.cache(host_id, record.clone());
            self.persist(host_id, &record);
        }
    }

    /// Write an enrolled record. The pairing secret is already spent, so a failed write is
    /// kept for a retry on the next handshake rather than lost at the next start.
    fn persist(&self, host_id: &str, record: &DeviceKeyRecord) {
        let mut unsaved = self.unsaved();
        match self.inner.store.try_save(host_id, record) {
            Ok(()) => {
                unsaved.remove(host_id);
            }
            Err(e) => {
                log::warn!("[client] device credential write failed ({e}); retrying on the next handshake");
                unsaved.insert(host_id.to_owned());
            }
        }
    }

    /// Retry a credential write that failed earlier for `host_id`.
    fn flush_unsaved(&self, host_id: &str) {
        let failed_commit = self.inner.store.take_write_failure(host_id);
        if !failed_commit && !self.unsaved().contains(host_id) {
            return;
        }
        if let Some(record) = self.record(host_id) {
            self.persist(host_id, &record);
        }
    }

    fn unsaved(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.inner
            .unsaved
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Clear trust for one host id from both memory and the backing store,
    /// leaving every other host's credential untouched.
    pub fn clear(&self, host_id: &str) {
        self.inner.store.clear(host_id);
        self.records().remove(host_id);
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
        self.clear_host_memory(host_id);
    }

    /// Durably forget the stored credential for `host_id`, surfacing store failures
    /// without clearing in-memory state so callers can keep the host row for retry.
    pub fn try_clear_host(&self, host_id: &str) -> Result<(), String> {
        self.inner.store.try_clear(host_id)?;
        self.clear_host_memory(host_id);
        Ok(())
    }

    /// Drop only the in-memory credential cache and matching pairing secret for `host_id`
    /// after a durable asynchronous delete (e.g. IndexedDB `clearAsync`) has committed.
    pub fn clear_host_memory(&self, host_id: &str) {
        self.inner.store.clear_memory(host_id);
        self.records().remove(host_id);
        self.unsaved().remove(host_id);
        // A grant is bound to the key just dropped: the next key cannot use it.
        self.inner
            .connect_grants
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(host_id);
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

    /// A route payload factory for this host. It never captures the shared token
    /// and never sends a relay pairing code (see [`Self::relay_route_payload_factory`]).
    pub fn route_payload_factory(
        &self,
        client_instance_id: String,
        install_device_id: String,
    ) -> impl Fn(&AuthChallenge) -> Result<Value, String> + Send + Sync + 'static {
        self.payload_factory(client_instance_id, install_device_id, false)
    }

    /// The payload factory for a race of Troupe Connect relay routes alone: the only
    /// caller that may send a relay pairing code, because each challenge it answers
    /// arrived inside an E2EE channel pinned to the host key (#2840 H3).
    pub fn relay_route_payload_factory(
        &self,
        client_instance_id: String,
        install_device_id: String,
    ) -> impl Fn(&AuthChallenge) -> Result<Value, String> + Send + Sync + 'static {
        self.payload_factory(client_instance_id, install_device_id, true)
    }

    fn payload_factory(
        &self,
        client_instance_id: String,
        install_device_id: String,
        relay_route: bool,
    ) -> impl Fn(&AuthChallenge) -> Result<Value, String> + Send + Sync + 'static {
        let auth = self.clone();
        move |challenge| {
            let mut payload = auth
                .payload_for(challenge, None, true, relay_route)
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

/// Whether an authenticate `payload` enrolls a key the host has not issued a
/// credential for yet (a pairing code, a Connect grant or the shared token). Only
/// then must the browser wait for the key's IndexedDB commit: an already-issued
/// `credential` goes out at once, and a failed write is retried on the next
/// handshake through `take_write_failure`, as native [`DeviceAuth::persist`] does.
#[must_use]
pub fn enrolls_new_key(payload: &Value) -> bool {
    let has = |key: &str| payload.get(key).and_then(Value::as_str).is_some();
    !has("credential") && ["pairingCode", "connectGrant", "token"].iter().any(|key| has(key))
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
#[path = "device_native_file.rs"]
pub mod native_file;

/// The extra fragment fields of a Troupe Connect relay pairing link (#2840 H3).
#[path = "device_relay_link.rs"]
pub mod relay_link;

/// Wall-clock milliseconds since the epoch, for grant expiry.
pub(crate) fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }
}

#[cfg(test)]
#[path = "device_tests.rs"]
mod tests;
