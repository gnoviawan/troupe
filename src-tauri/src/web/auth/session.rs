//! Memory-only HTTP challenge and device session authority.
use std::{collections::{HashMap, HashSet, VecDeque}, net::SocketAddr, sync::Arc};
use parking_lot::Mutex;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use subtle::ConstantTimeEq;
use crate::web::capabilities::WriteFlags;
use crate::web::host_policy::RemotePolicy;
use super::{challenge::{Challenge, now}, principal::{RemoteAuth, state_refusal}, registry::Device};

struct Session {
    bearer: String,
    device_id: String,
    expires_at: u64,
    auth: Arc<RemoteAuth>,
}

const EXPIRED_BEARER_RECORD_LIMIT: usize = 4096;

#[derive(Default)]
struct ExpiredBearers {
    order: VecDeque<[u8; 32]>,
    fingerprints: HashSet<[u8; 32]>,
}

impl ExpiredBearers {
    fn remember(&mut self, fingerprint: [u8; 32]) {
        if self.fingerprints.contains(&fingerprint) { return; }
        while self.order.len() >= EXPIRED_BEARER_RECORD_LIMIT {
            if let Some(oldest) = self.order.pop_front() {
                self.fingerprints.remove(&oldest);
            }
        }
        self.order.push_back(fingerprint);
        self.fingerprints.insert(fingerprint);
    }

    fn contains(&self, fingerprint: &[u8; 32]) -> bool {
        self.fingerprints.contains(fingerprint)
    }
}

fn bearer_fingerprint(bearer: &str) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, bearer.as_bytes());
    digest.as_ref().try_into().expect("SHA-256 fingerprint length")
}

fn prune_expired(sessions: &mut Vec<Session>, expired: &mut ExpiredBearers, time: u64) {
    let mut index = 0;
    while index < sessions.len() {
        if sessions[index].expires_at <= time {
            let removed = sessions.swap_remove(index);
            expired.remember(bearer_fingerprint(&removed.bearer));
        } else {
            index += 1;
        }
    }
}

pub struct Sessions {
    secret: ring::hmac::Key,
    dir: Mutex<Option<std::path::PathBuf>>,
    used: Mutex<HashMap<String, u64>>,
    sessions: Mutex<Vec<Session>>,
    expired: Mutex<ExpiredBearers>,
}
impl Default for Sessions {
    fn default() -> Self {
        let mut secret = [0; 32];
        getrandom::getrandom(&mut secret).expect("session authentication entropy");
        Self { secret: ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &secret), dir: Mutex::new(None), used: Mutex::new(HashMap::new()), sessions: Mutex::new(Vec::new()), expired: Mutex::new(ExpiredBearers::default()) }
    }
}
impl Sessions {
    pub fn challenge(&self, dir: std::path::PathBuf) -> Result<serde_json::Value, &'static str> {
        self.challenge_for(dir, std::net::Ipv4Addr::LOCALHOST.into())
    }
    pub fn challenge_for(&self, dir: std::path::PathBuf, _peer: std::net::IpAddr) -> Result<serde_json::Value, &'static str> {
        let auth = RemoteAuth::shared(dir.clone()).map_err(|_| "AUTH_UNAVAILABLE")?;
        *self.dir.lock() = Some(dir);
        let expires = now() + 30_000;
        let mut bytes = [0; 24];
        getrandom::getrandom(&mut bytes[..16]).map_err(|_| "AUTH_UNAVAILABLE")?;
        bytes[16..].copy_from_slice(&expires.to_be_bytes());
        let tag = ring::hmac::sign(&self.secret, &bytes);
        let nonce = B64.encode([bytes.as_slice(), tag.as_ref()].concat());
        Ok(serde_json::json!({"hostId":auth.host().id,"nonce":nonce,"expiresAt":expires}))
    }
    #[cfg(test)]
    pub fn issue(&self, payload: &serde_json::Value) -> Result<serde_json::Value, &'static str> {
        self.issue_for(
            payload,
            SocketAddr::from(([0, 0, 0, 0], 0)),
            WriteFlags {
                allow_remote_writes: false,
                shared_live_writes_denied: false,
            },
            crate::web::host_policy::current(),
        )
    }

    pub fn issue_for(
        &self,
        payload: &serde_json::Value,
        write_peer: SocketAddr,
        write_flags: WriteFlags,
        policy: RemotePolicy,
    ) -> Result<serde_json::Value, &'static str> {
        let nonce = payload["nonce"].as_str().ok_or("AUTH_REPLAY")?;
        let bytes = B64.decode(nonce).map_err(|_| "AUTH_INVALID_SIGNATURE")?;
        if bytes.len() != 56 { return Err("AUTH_INVALID_SIGNATURE"); }
        ring::hmac::verify(&self.secret, &bytes[..24], &bytes[24..]).map_err(|_| "AUTH_INVALID_SIGNATURE")?;
        let expires = u64::from_be_bytes(bytes[16..24].try_into().unwrap());
        if now() >= expires { return Err("AUTH_EXPIRED"); }
        if self.used.lock().get(nonce).is_some_and(|exp| *exp > now()) {
            return Err("AUTH_REPLAY");
        }
        let dir = self.dir.lock().clone().ok_or("AUTH_UNAVAILABLE")?;
        let mut challenge = Challenge::http(dir, nonce.to_owned(), expires, write_peer, write_flags, policy)
            .map_err(|e| e.code())?;
        payload["deviceId"].as_str().filter(|id| !id.is_empty()).ok_or("AUTH_INVALID_REQUEST")?;
        if payload.get("connectGrant").is_some() {
            return Err("AUTH_INVALID_SECRET");
        }
        let (device, _) = challenge.authenticate(payload).map_err(|e| match e {
            super::challenge::Error::Revoked => "DEVICE_REVOKED",
            super::challenge::Error::NotApproved => "DEVICE_REJECTED",
            _ => e.code(),
        })?;
        let mut used = self.used.lock();
        used.retain(|_, expiry| *expiry > now());
        if used.insert(nonce.to_owned(), expires).is_some() { return Err("AUTH_REPLAY"); }
        drop(used);
        let auth = challenge.remote_auth();
        if let Some((code, _)) = state_refusal(auth.live_state(&device.id)) { return Err(code); }
        let mut bytes = [0; 32];
        getrandom::getrandom(&mut bytes).map_err(|_| "AUTH_UNAVAILABLE")?;
        let token = B64.encode(bytes);
        let expires = now() + 300_000;
        let mut sessions = self.sessions.lock();
        let mut expired = self.expired.lock();
        prune_expired(&mut sessions, &mut expired, now());
        drop(expired);
        if sessions.len() >= 4096 { return Err("AUTH_UNAVAILABLE"); }
        sessions.push(Session { bearer: token.clone(), device_id: device.id, expires_at: expires, auth });
        log::info!("Signed HTTP device session issued");
        Ok(serde_json::json!({"session":token,"expiresAt":expires}))
    }
    pub fn drop_device(&self, device_id: &str) {
        self.sessions.lock().retain(|session| session.device_id != device_id);
    }

    pub fn resolve(&self, token: &str) -> Result<Device, &'static str> {
        self.resolve_at(token, now())
    }
    fn resolve_at(&self, token: &str, time: u64) -> Result<Device, &'static str> {
        let mut sessions = self.sessions.lock();
        let mut expired = self.expired.lock();
        prune_expired(&mut sessions, &mut expired, time);
        let expired_session = expired.contains(&bearer_fingerprint(token));
        drop(expired);
        if expired_session { return Err("AUTH_EXPIRED"); }
        let entry = sessions.iter().find(|s| bool::from(s.bearer.as_bytes().ct_eq(token.as_bytes()))).ok_or("UNAUTHORIZED")?;
        entry.auth.with_registry(|registry| {
            let device = registry.devices.iter().find(|d| d.id == entry.device_id).ok_or("DEVICE_REVOKED")?;
            if device.revoked { return Err("DEVICE_REVOKED"); }
            match device.approval {
                super::registry::Approval::Approved => Ok(device.clone()),
                super::registry::Approval::Pending => Err("DEVICE_PENDING"),
                super::registry::Approval::Rejected => Err("DEVICE_REJECTED"),
            }
        })
    }
}



#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChallengeReply { pub host_id: String, pub nonce: String, pub expires_at: u64 }

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionRequest {
    pub device_id: String,
    pub credential: String,
    pub public_spki: String,
    pub signature: String,
    pub nonce: String,
}

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionReply { pub session: String, pub expires_at: u64 }

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
