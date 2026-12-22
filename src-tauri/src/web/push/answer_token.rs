//! HMAC-signed, single-use permission answers carried inside push payloads.
//!
//! The token is the only credential the unauthenticated answer endpoint needs.
//! Its host secret lives in the owner-only remote-state directory and is never
//! logged; the store keeps only SHA-256 fingerprints of spent tokens.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::web::auth::persistence;

pub const ANSWER_TOKEN_TTL_MS: u64 = 10 * 60 * 1000;
const MAX_TOKEN_BYTES: usize = 4096;
const SECRET_BYTES: usize = 32;
const FILE_NAME: &str = "push-answer.json";

/// The permission-choice set a token may select. `allow_option_id` is absent
/// on a Reject-only notification, so its token carries no approval authority.
/// `reject_option_id` is absent when the request offered no `reject_once`; a
/// reject then cancels it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerClaims {
    pub v: u32,
    pub jti: String,
    pub host_id: String,
    pub request_id: String,
    pub device_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reject_option_id: Option<String>,
    pub expires_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    Invalid,
    Expired,
    Replay,
    Unavailable,
}

impl TokenError {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Invalid => "PUSH_ANSWER_INVALID",
            Self::Expired => "PUSH_ANSWER_EXPIRED",
            Self::Replay => "PUSH_ANSWER_REPLAYED",
            Self::Unavailable => "PUSH_ANSWER_UNAVAILABLE",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredAuthority {
    version: u32,
    secret: String,
    #[serde(default)]
    used: BTreeMap<String, u64>,
}

impl StoredAuthority {
    fn create() -> Result<Self, TokenError> {
        let mut secret = [0; SECRET_BYTES];
        getrandom::getrandom(&mut secret).map_err(|_| TokenError::Unavailable)?;
        Ok(Self {
            version: 1,
            secret: B64.encode(secret),
            used: BTreeMap::new(),
        })
    }

    fn validate(&self) -> Result<(), TokenError> {
        if self.version != 1 {
            return Err(TokenError::Unavailable);
        }
        let secret = B64.decode(&self.secret).map_err(|_| TokenError::Unavailable)?;
        if secret.len() != SECRET_BYTES {
            return Err(TokenError::Unavailable);
        }
        Ok(())
    }
}

fn fingerprint(token: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, token.as_bytes());
    digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn path_for(dir: &Path) -> Result<PathBuf, TokenError> {
    Ok(persistence::remote(dir)
        .map_err(|_| TokenError::Unavailable)?
        .join(FILE_NAME))
}

fn read_existing(path: &Path) -> Result<StoredAuthority, TokenError> {
    let stored: StoredAuthority = persistence::read(path).map_err(|_| TokenError::Unavailable)?;
    stored.validate()?;
    Ok(stored)
}

fn load_or_create(dir: &Path) -> Result<(PathBuf, StoredAuthority), TokenError> {
    let path = path_for(dir)?;
    if std::fs::symlink_metadata(&path).is_ok() {
        return read_existing(&path).map(|stored| (path, stored));
    }
    let created = StoredAuthority::create()?;
    match persistence::write(&path, &created, true) {
        Ok(()) => Ok((path, created)),
        Err(_) => {
            // Another host process may have won the first-create race. Accept
            // only a valid winner; every other failure stays unavailable.
            read_existing(&path).map(|stored| (path, stored))
        }
    }
}

/// Per-host token authority. One instance lives on `RemoteAuth`, so the push
/// dispatcher and the HTTP endpoint share both the secret and the spent set.
pub struct AnswerAuthority {
    dir: PathBuf,
    stored: Mutex<Option<StoredAuthority>>,
}

impl AnswerAuthority {
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            stored: Mutex::new(None),
        }
    }

    fn load(&self) -> Result<(PathBuf, StoredAuthority), TokenError> {
        // Held through the first load: a slower loader must not overwrite the
        // spent records another caller added in the meantime.
        let mut guard = self.stored.lock();
        if let Some(stored) = guard.as_ref() {
            return Ok((path_for(&self.dir)?, stored.clone()));
        }
        let (path, stored) = load_or_create(&self.dir)?;
        *guard = Some(stored.clone());
        Ok((path, stored))
    }

    /// Mint a token bound to the host, request, device and exact option ids
    /// the two push actions select. `now_ms` is injectable for tests.
    pub fn mint_at(
        &self,
        host_id: &str,
        request_id: &str,
        device_id: &str,
        allow_option_id: Option<&str>,
        reject_option_id: Option<&str>,
        now_ms: u64,
    ) -> Result<String, TokenError> {
        let (_, stored) = self.load()?;
        let secret = B64.decode(&stored.secret).map_err(|_| TokenError::Unavailable)?;
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &secret);
        let mut jti = [0; 24];
        getrandom::getrandom(&mut jti).map_err(|_| TokenError::Unavailable)?;
        let claims = AnswerClaims {
            v: 1,
            jti: B64.encode(jti),
            host_id: host_id.to_string(),
            request_id: request_id.to_string(),
            device_id: device_id.to_string(),
            allow_option_id: allow_option_id.map(str::to_string),
            reject_option_id: reject_option_id.map(str::to_string),
            expires_at: now_ms.saturating_add(ANSWER_TOKEN_TTL_MS),
        };
        let bytes = serde_json::to_vec(&claims).map_err(|_| TokenError::Unavailable)?;
        let tag = ring::hmac::sign(&key, &bytes);
        Ok(format!("v1.{}.{}", B64.encode(bytes), B64.encode(tag.as_ref())))
    }

    /// Verify signature, shape and expiry. This does not spend the token:
    /// [`Self::consume`] is the atomic replay barrier once every other check
    /// (host and live device capability) has passed.
    pub fn verify_at(&self, token: &str, now_ms: u64) -> Result<AnswerClaims, TokenError> {
        if token.len() > MAX_TOKEN_BYTES {
            return Err(TokenError::Invalid);
        }
        let mut parts = token.split('.');
        if parts.next() != Some("v1") {
            return Err(TokenError::Invalid);
        }
        let (Some(payload), Some(signature), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(TokenError::Invalid);
        };
        let bytes = B64.decode(payload).map_err(|_| TokenError::Invalid)?;
        let signature = B64.decode(signature).map_err(|_| TokenError::Invalid)?;
        let (_, stored) = self.load()?;
        let secret = B64.decode(&stored.secret).map_err(|_| TokenError::Unavailable)?;
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &secret);
        ring::hmac::verify(&key, &bytes, &signature).map_err(|_| TokenError::Invalid)?;
        let claims: AnswerClaims = serde_json::from_slice(&bytes).map_err(|_| TokenError::Invalid)?;
        if claims.v != 1
            || claims.host_id.is_empty()
            || claims.request_id.is_empty()
            || claims.device_id.is_empty()
            || claims.allow_option_id.as_deref() == Some("")
        {
            return Err(TokenError::Invalid);
        }
        if now_ms >= claims.expires_at {
            return Err(TokenError::Expired);
        }
        Ok(claims)
    }

    /// Spend `token` until `expires_at`. The spent record is a fingerprint,
    /// never the token, and expires out of the small JSON file.
    pub fn consume(&self, token: &str, expires_at: u64, now_ms: u64) -> Result<(), TokenError> {
        let (path, mut stored) = self.load()?;
        let mut guard = self.stored.lock();
        // Reload inside the lock so two consume calls on this authority cannot
        // both pass on a stale snapshot.
        if let Some(current) = guard.as_ref() {
            stored = current.clone();
        }
        stored.used.retain(|_, expiry| *expiry > now_ms);
        let fingerprint = fingerprint(token);
        if stored.used.contains_key(&fingerprint) {
            return Err(TokenError::Replay);
        }
        stored.used.insert(fingerprint.clone(), expires_at);
        if persistence::write(&path, &stored, false).is_err() {
            // The atomic rename can land before the directory-sync failure the
            // writer reports. Treat a visible fingerprint as spent; without it
            // the answer is not sent and the token may be retried.
            match read_existing(&path) {
                Ok(persisted) if persisted.used.contains_key(&fingerprint) => stored = persisted,
                _ => return Err(TokenError::Unavailable),
            }
        }
        *guard = Some(stored);
        Ok(())
    }
}
