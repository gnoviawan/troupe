use std::{collections::{BTreeSet, HashMap}, path::Path, time::Instant};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{Deserialize, Serialize};
use troupe_protocol::ws::PushKind;
use crate::web::auth::{persistence, principal::{DevicePrincipal, RemoteAuth, state_refusal}, registry::{Approval, DeviceRegistry}};

const MAX_STORAGE_BYTES: usize = 1024 * 1024;

pub type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub id: String, pub device_id: String, pub endpoint: String, pub p256dh: String,
    pub auth: String, pub origin: String, pub hide_content: bool, pub created_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// The only pushes this device asked for; `None` is every push.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<BTreeSet<PushKind>>,
}
impl Subscription {
    #[must_use]
    pub fn wants(&self, kind: PushKind) -> bool { self.kinds.as_ref().is_none_or(|kinds| kinds.contains(&kind)) }
}
#[derive(Serialize, Deserialize)]
pub struct Stored { pub version: u32, pub generation: u64, pub subscriptions: Vec<Subscription> }
#[derive(Default)]
pub struct Subscriptions { attempts: HashMap<String, Vec<Instant>> }
impl Stored {
    pub fn load(dir: &Path, generation: u64) -> Result<Self> {
        let path = persistence::remote(dir).map_err(|_| "PUSH_STORAGE")?.join("push.json");
        let mut stored: Self = match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self { version: 1, generation, subscriptions: vec![] },
            Err(_) => return Err("PUSH_STORAGE"),
            Ok(m) => {
                if m.len() > MAX_STORAGE_BYTES as u64 { return Err("PUSH_STORAGE"); }
                persistence::read(&path).map_err(|_| "PUSH_STORAGE")?
            }
        };
        let mut ids = std::collections::HashSet::new();
        for record in &mut stored.subscriptions {
            if record.id.is_empty() || record.device_id.is_empty() || !ids.insert(record.id.clone()) { return Err("PUSH_STORAGE"); }
            let payload = troupe_protocol::ws::PushSubscribePayload { subscription: troupe_protocol::ws::PushSubscription { endpoint: record.endpoint.clone(), keys: troupe_protocol::ws::PushKeys { p256dh: record.p256dh.clone(), auth: record.auth.clone() }, expiration_time: None }, origin: record.origin.clone(), hide_content: record.hide_content, kinds: None };
            record.endpoint = validate_canonical(&payload).map_err(|_| "PUSH_STORAGE")?;
        }
        if stored.generation != generation { stored.subscriptions.clear(); stored.generation = generation; }
        Ok(stored)
    }
    pub(super) fn save(&self, dir: &Path) -> Result<()> {
        if serde_json::to_vec(self).map_err(|_| "PUSH_STORAGE")?.len() > MAX_STORAGE_BYTES { return Err("PUSH_STORAGE"); }
        let path = persistence::remote(dir).map_err(|_| "PUSH_STORAGE")?.join("push.json");
        persistence::write(&path, self, false).map_err(|_| "PUSH_STORAGE")
    }
    pub fn active(&self, registry: &DeviceRegistry) -> Vec<Subscription> {
        self.active_at(registry, now())
    }
    pub fn active_at(&self, registry: &DeviceRegistry, now_ms: u64) -> Vec<Subscription> {
        if self.generation != registry.identity_generation { return vec![]; }
        self.subscriptions
            .iter()
            .filter(|s| s.expires_at.is_none_or(|expires| expires > now_ms))
            .filter(|s| {
                registry.devices.iter().any(|d| {
                    d.id == s.device_id
                        && !d.revoked
                        && d.approval == Approval::Approved
                        && d.origin != crate::web::auth::registry::DeviceOrigin::Compat
                })
            })
            .cloned()
            .collect()
    }
}
pub fn authorize(auth: &RemoteAuth, principal: &DevicePrincipal) -> Result<String> {
    let (device_id, _, _) = principal.signed_device().ok_or("AUTH_NOT_A_DEVICE")?;
    if let Some((code, _)) = state_refusal(auth.live_state(device_id)) { return Err(code); }
    Ok(device_id.into())
}
pub fn validate(payload: &troupe_protocol::ws::PushSubscribePayload) -> Result<()> {
    validate_canonical(payload).map(|_| ())
}
fn validate_canonical(payload: &troupe_protocol::ws::PushSubscribePayload) -> Result<String> {
    let subscription = &payload.subscription;
    if serde_json::to_vec(payload).map_err(|_| "PUSH_INVALID")?.len() > 8192 { return Err("PUSH_TOO_LARGE"); }
    let endpoint = canonical_endpoint(&subscription.endpoint)?;
    let key = B64.decode(&subscription.keys.p256dh).map_err(|_| "PUSH_INVALID_P256DH")?;
    if key.len() != 65 || key[0] != 4 || p256::PublicKey::from_sec1_bytes(&key).is_err() { return Err("PUSH_INVALID_P256DH"); }
    if B64.decode(&subscription.keys.auth).map_err(|_| "PUSH_INVALID_AUTH")?.len() != 16 { return Err("PUSH_INVALID_AUTH"); }
    let origin = reqwest::Url::parse(&payload.origin).map_err(|_| "PUSH_INVALID_ORIGIN")?;
    if !(origin.scheme() == "https" || (origin.scheme() == "http" && origin.host_str() == Some("localhost")))
        || origin.host_str().is_none() || !origin.username().is_empty() || origin.password().is_some()
        || origin.query().is_some() || origin.fragment().is_some() || origin.path() != "/" {
        return Err("PUSH_INVALID_ORIGIN");
    }
    if subscription.expiration_time.is_some_and(|time| time <= now()) { return Err("PUSH_INVALID_EXPIRATION"); }
    Ok(endpoint)
}
fn canonical_endpoint(endpoint: &str) -> Result<String> {
    let url = super::sender::validate_endpoint(endpoint).map_err(|_| "PUSH_INVALID_ENDPOINT")?;
    let host = url.host_str().ok_or("PUSH_INVALID_ENDPOINT")?.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() { return Err("PUSH_INVALID_ENDPOINT"); }
    let host = if host.parse::<std::net::Ipv6Addr>().is_ok() { format!("[{host}]") } else { host };
    let mut tail = url.path().to_string();
    if let Some(query) = url.query() { tail.push('?'); tail.push_str(query); }
    Ok(format!("{}://{}{}", url.scheme().to_ascii_lowercase(), host, decode_unreserved(&tail)))
}
fn decode_unreserved(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = String::with_capacity(input.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                let byte = high * 16 + low;
                if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                    decoded.push(byte as char);
                    index += 3;
                    continue;
                }
            }
        }
        decoded.push(bytes[index] as char);
        index += 1;
    }
    decoded
}
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis().min(u64::MAX as u128) as u64 }
impl Subscriptions {
    pub fn subscribe(&mut self, auth: &RemoteAuth, principal: &DevicePrincipal, payload: troupe_protocol::ws::PushSubscribePayload) -> Result<String> {
        let device_id = authorize(auth, principal)?;
        let attempts = self.attempts.entry(device_id.clone()).or_default();
        attempts.retain(|at| at.elapsed().as_secs() < 60);
        if attempts.len() >= 10 { return Err("PUSH_RATE_LIMITED"); }
        attempts.push(Instant::now());
        let endpoint = validate_canonical(&payload)?;
        let registry = auth.registry.read();
        if !registry.devices.iter().any(|d| d.id == device_id && !d.revoked && d.approval == Approval::Approved) { return Err("DEVICE_REVOKED"); }
        let mut stored = Stored::load(&auth.storage_dir, registry.identity_generation)?;
        stored.subscriptions = stored.active(&registry);
        let existing = stored.subscriptions.iter().position(|s| s.device_id == device_id && s.endpoint == endpoint);
        if existing.is_none() && stored.subscriptions.iter().filter(|s| s.device_id == device_id).count() >= 4 { return Err("PUSH_LIMIT"); }
        let id = existing.map(|i| stored.subscriptions[i].id.clone()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let created_at = existing.map(|i| stored.subscriptions[i].created_at).unwrap_or_else(now);
        let asked = payload.kinds.as_ref().map(BTreeSet::len);
        let record = Subscription { id: id.clone(), device_id, endpoint, p256dh: payload.subscription.keys.p256dh, auth: payload.subscription.keys.auth, origin: payload.origin, hide_content: payload.hide_content, created_at, expires_at: payload.subscription.expiration_time, kinds: payload.kinds };
        if let Some(i) = existing { stored.subscriptions[i] = record; } else { stored.subscriptions.push(record); }
        stored.save(&auth.storage_dir)?;
        match asked {
            Some(kinds) => log::info!("Remote push subscription stored for {kinds} kinds of push"),
            None => log::info!("Remote push subscription stored for every push"),
        }
        Ok(id)
    }
    pub fn unsubscribe(&mut self, auth: &RemoteAuth, principal: &DevicePrincipal, id: &str) -> Result<()> {
        let device = authorize(auth, principal)?;
        let registry = auth.registry.read();
        if !registry.devices.iter().any(|d| d.id == device && !d.revoked && d.approval == Approval::Approved) { return Err("DEVICE_REVOKED"); }
        let mut stored = Stored::load(&auth.storage_dir, registry.identity_generation)?;
        stored.subscriptions = stored.active(&registry);
        let index = stored.subscriptions.iter().position(|s| s.device_id == device && s.id == id).ok_or("PUSH_NOT_FOUND")?;
        stored.subscriptions.remove(index);
        stored.save(&auth.storage_dir)?;
        log::info!("Remote push subscription removed");
        Ok(())
    }
    pub fn revoke(&mut self, auth: &RemoteAuth, device: &str) -> Result<()> {
        let registry = auth.registry.read();
        let mut stored = Stored::load(&auth.storage_dir, registry.identity_generation)?;
        stored.subscriptions.retain(|s| s.device_id != device);
        stored.save(&auth.storage_dir)
    }
    pub fn remove_gone(&mut self, auth: &RemoteAuth, id: &str) -> Result<bool> {
        let registry = auth.registry.read();
        let mut stored = Stored::load(&auth.storage_dir, registry.identity_generation)?;
        let before = stored.subscriptions.len();
        stored.subscriptions.retain(|s| s.id != id);
        if stored.subscriptions.len() == before {
            return Ok(false);
        }
        stored.save(&auth.storage_dir)?;
        log::info!("Remote push subscription removed after 404/410");
        Ok(true)
    }
}
