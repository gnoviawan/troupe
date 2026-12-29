//! Short-lived single-use device pairing codes.
//!
//! The plaintext code exists only in the create reply and the redeeming
//! client's memory. The host keeps its SHA-256 digest, in memory and under the
//! same service lock as registry mutation, so a restart or a host state copy
//! cannot redeem it later.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use sha2::{Digest, Sha256};

use crate::web::capabilities::{write_decision_with_policy, WriteFlags};
use crate::web::host_policy::RemotePolicy;
use crate::web::ws::{Outbound, OutboundSender, SequencedEvent};

use super::principal::{DevicePrincipal, RemoteAuth};
use super::registry::{Access, Approval, Device, DeviceRegistry};
use troupe_protocol::ws::DevicePairedEvent;

pub const PAIRING_TTL_MS: u64 = 120_000;
pub const MAX_PENDING_DEVICES: usize = 32;
const PEER_ATTEMPT_LIMIT: u32 = 10;
const GLOBAL_ATTEMPT_LIMIT: u32 = 60;
/// Attempts per minute across every Troupe Connect relay channel. Relay
/// channels (`relay:{channel}` rate peers) never draw on the LAN/tunnel global
/// budget, so a relay flood cannot block LAN or tunnel pairing (#2844 review).
const RELAY_ATTEMPT_LIMIT: u32 = 60;
const RATE_WINDOW_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    PolicyOff,
    InvalidCode,
    ExpiredCode,
    ConsumedCode,
    WrongKey,
    RateLimited,
    PendingLimit,
    NotAuthorized,
    InvalidDeviceField,
    Revoked,
    NotApproved,
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "AUTH_UNAVAILABLE",
            Self::PolicyOff => crate::web::host_policy::REMOTE_POLICY_OFF_CODE,
            Self::InvalidCode => "PAIRING_INVALID",
            Self::ExpiredCode => "PAIRING_EXPIRED",
            Self::ConsumedCode => "PAIRING_CONSUMED",
            Self::WrongKey => "PAIRING_WRONG_KEY",
            Self::RateLimited => "PAIRING_RATE_LIMITED",
            Self::PendingLimit => "PAIRING_PENDING_LIMIT",
            Self::NotAuthorized => "PAIRING_NOT_AUTHORIZED",
            Self::InvalidDeviceField => "PAIRING_INVALID_DEVICE",
            Self::Revoked => "AUTH_REVOKED",
            Self::NotApproved => "AUTH_NOT_APPROVED",
        }
    }
}

struct PairingCode {
    expires_at: u64,
    access: Access,
    consumed: bool,
    /// The signed device that created the code; `None` for the host.
    issuer: Option<String>,
}

struct Recovery {
    device_id: String,
    public_spki: String,
    credential: String,
    approval_code: Option<String>,
    expires_at: u64,
}

/// A redemption whose atomic registry write reported an error without
/// proving whether the rename landed. The code is already burned: retrying it
/// may reconcile the persisted device and recover this same credential, but
/// it must never mint a second device.
#[derive(Clone)]
struct UncertainRedemption {
    device: Device,
    credential: String,
    approval_code: Option<String>,
    expires_at: u64,
}

#[derive(Default)]
struct RateBucket {
    window_start: u64,
    count: u32,
}

impl RateBucket {
    fn admit(&mut self, now: u64, limit: u32) -> bool {
        if now.saturating_sub(self.window_start) >= RATE_WINDOW_MS {
            self.window_start = now;
            self.count = 0;
        }
        if self.count >= limit {
            return false;
        }
        self.count += 1;
        true
    }
}

pub(crate) struct PairingStore {
    codes: HashMap<String, PairingCode>,
    recovery: HashMap<String, Recovery>,
    uncertain: HashMap<String, UncertainRedemption>,
    peers: HashMap<String, RateBucket>,
    global: RateBucket,
    relay: RateBucket,
}

impl PairingStore {
    pub(crate) fn new() -> Self {
        Self {
            codes: HashMap::new(),
            recovery: HashMap::new(),
            uncertain: HashMap::new(),
            peers: HashMap::new(),
            global: RateBucket::default(),
            relay: RateBucket::default(),
        }
    }

    fn prune(&mut self, now: u64) {
        // Expired codes stay for one extra TTL so redemption can distinguish
        // an expired code from an unknown one, then leave memory altogether.
        self.codes
            .retain(|_, code| now.saturating_sub(code.expires_at) <= PAIRING_TTL_MS);
        self.recovery.retain(|_, recovery| recovery.expires_at > now);
        self.uncertain.retain(|_, uncertain| uncertain.expires_at > now);
        self.peers
            .retain(|_, bucket| now.saturating_sub(bucket.window_start) < RATE_WINDOW_MS);
    }

    fn admit_attempt(&mut self, peer: &str, now: u64) -> bool {
        let (shared, limit) = if peer.starts_with(crate::remote::relay_channel_tag::RELAY_RATE_PEER_PREFIX) {
            (&mut self.relay, RELAY_ATTEMPT_LIMIT)
        } else {
            (&mut self.global, GLOBAL_ATTEMPT_LIMIT)
        };
        if !shared.admit(now, limit) {
            return false;
        }
        self.peers.entry(peer.to_string()).or_default().admit(now, PEER_ATTEMPT_LIMIT)
    }
}

/// The plaintext grant returned once to the trusted operator.
pub struct PairingGrant {
    pub code: String,
    pub expires_at: u64,
    pub access: Access,
}

/// A successful redemption. `credential` is plaintext only in memory long
/// enough to serialize the lost-or-delivered enrollment reply.
pub struct PairingRedemption {
    pub device: Device,
    pub credential: String,
    pub approval_code: Option<String>,
    pub recovered: bool,
}

impl std::fmt::Debug for PairingGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingGrant")
            .field("code", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .field("access", &self.access)
            .finish()
    }
}

impl std::fmt::Debug for PairingRedemption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingRedemption")
            .field("device", &self.device)
            .field("credential", &"[REDACTED]")
            .field("approval_code", &self.approval_code.as_ref().map(|_| "[REDACTED]"))
            .field("recovered", &self.recovered)
            .finish()
    }
}

#[derive(Clone)]
pub(crate) struct TrustSocket {
    principal: DevicePrincipal,
    outbound: OutboundSender,
}

fn auth_cache_key(dir: &Path) -> PathBuf {
    super::principal::normalized_state_dir(dir)
}

/// Host-local sockets are trust notice recipients before remote access exists.
/// Keeping these registrations outside `RemoteAuth` is what lets a desktop
/// IPC client authenticate without creating `<state>/remote/`; the entries are
/// copied into the service when pairing or a remote challenge first opens it.
static PENDING_HOST_LOCAL_SOCKETS: OnceLock<parking_lot::RwLock<HashMap<PathBuf, Vec<TrustSocket>>>> =
    OnceLock::new();

fn pending_host_local_sockets(
) -> &'static parking_lot::RwLock<HashMap<PathBuf, Vec<TrustSocket>>> {
    PENDING_HOST_LOCAL_SOCKETS.get_or_init(|| parking_lot::RwLock::new(HashMap::new()))
}

/// Removes a host-local socket from the pre-activation registry and, when the
/// remote service has since opened, from that service's live trust sockets.
pub(crate) struct HostLocalTrustRegistration {
    dir: PathBuf,
    connection_id: String,
}

impl Drop for HostLocalTrustRegistration {
    fn drop(&mut self) {
        let key = auth_cache_key(&self.dir);
        let mut pending = pending_host_local_sockets().write();
        let empty = if let Some(sockets) = pending.get_mut(&key) {
            sockets.retain(|socket| socket.outbound.connection_label() != self.connection_id);
            sockets.is_empty()
        } else {
            false
        };
        if empty {
            pending.remove(&key);
        }
        drop(pending);
        if let Some(auth) = RemoteAuth::shared_open(&self.dir) {
            auth.remove_trust_socket(&self.connection_id);
        }
    }
}

/// Remember a host-local socket without opening the remote-device service.
/// If that service is already open, the socket joins its live registry at
/// once; otherwise `RemoteAuth::activate_host_local_sockets` copies this
/// registration when pairing or a remote challenge first opens the service.
pub(crate) fn register_host_local_socket(
    dir: PathBuf,
    connection_id: String,
    principal: DevicePrincipal,
    outbound: OutboundSender,
) -> HostLocalTrustRegistration {
    let socket = TrustSocket {
        principal,
        outbound: outbound.with_connection_label(connection_id.clone()),
    };
    let key = auth_cache_key(&dir);
    {
        let mut pending = pending_host_local_sockets().write();
        let sockets = pending.entry(key).or_default();
        sockets.retain(|existing| existing.outbound.connection_label() != connection_id);
        sockets.push(socket.clone());
    }
    if let Some(auth) = RemoteAuth::shared_open(&dir) {
        auth.add_trust_socket(connection_id.clone(), socket.principal.clone(), socket.outbound.clone());
    }
    HostLocalTrustRegistration { dir, connection_id }
}

pub(crate) struct TrustSocketRegistration {
    auth: std::sync::Weak<RemoteAuth>,
    connection_id: String,
}

impl Drop for TrustSocketRegistration {
    fn drop(&mut self) {
        if let Some(auth) = self.auth.upgrade() {
            auth.remove_trust_socket(&self.connection_id);
        }
    }
}

/// Whether this principal may create pairing codes.
pub fn can_create_pairing(principal: &DevicePrincipal) -> bool {
    match principal {
        DevicePrincipal::HostLocal { .. } => true,
        DevicePrincipal::Device { access, approval, .. } => {
            matches!(access, Access::FullControl) && matches!(approval, Approval::Approved)
        }
        DevicePrincipal::Legacy { .. } => false,
    }
}

/// Whether this principal may create pairing codes under the registry's live
/// state. `create_pairing` evaluates this inside its registry critical
/// section so a downgrade, revocation or rejection landing while the share
/// route resolves cannot mint a code afterward.
pub(crate) fn live_can_create_pairing(
    principal: &DevicePrincipal,
    registry: &DeviceRegistry,
) -> bool {
    match principal {
        DevicePrincipal::HostLocal { .. } => true,
        DevicePrincipal::Device { device_id, .. } => registry
            .devices
            .iter()
            .find(|device| device.id == *device_id)
            .is_some_and(|device| {
                !device.revoked
                    && matches!(device.access, Access::FullControl)
                    && matches!(device.approval, Approval::Approved)
            }),
        DevicePrincipal::Legacy { .. } => false,
    }
}

fn random_bytes() -> Result<[u8; 32], Error> {
    let mut bytes = [0; 32];
    getrandom::getrandom(&mut bytes).map_err(|_| Error::Unavailable)?;
    Ok(bytes)
}

fn secret_hash(secret: &str) -> String {
    B64.encode(Sha256::digest(secret.as_bytes()))
}


fn six_digits() -> Result<String, Error> {
    let mut bytes = [0; 4];
    getrandom::getrandom(&mut bytes).map_err(|_| Error::Unavailable)?;
    Ok(format!("{:06}", u32::from_be_bytes(bytes) % 1_000_000))
}

fn hidden_unicode_control(c: char) -> bool {
    matches!(
        c,
        // Zero-width spaces/joiners and directional marks.
        '\u{200b}'..='\u{200f}'
        // Directional embeddings and overrides.
        | '\u{202a}'..='\u{202e}'
        // Word joiner, invisible operators, and directional isolates.
        | '\u{2060}'..='\u{206f}'
        // Soft hyphen, BOM/zero-width no-break space and Unicode tag characters.
        | '\u{00ad}' | '\u{feff}' | '\u{e0000}'..='\u{e0fff}'
    )
}

pub(crate) fn validate_device_field(value: Option<&str>, limit: usize) -> Result<String, Error> {
    let value = value.ok_or(Error::InvalidDeviceField)?;
    if value.is_empty()
        || value.chars().count() > limit
        || value.chars().any(|c| c.is_control() || hidden_unicode_control(c))
    {
        return Err(Error::InvalidDeviceField);
    }
    Ok(value.to_string())
}

fn persisted_redemption(registry: &DeviceRegistry, device: &Device) -> Option<Device> {
    registry
        .devices
        .iter()
        .find(|stored| {
            stored.id == device.id
                && stored.public_spki == device.public_spki
                && stored.credential_hash == device.credential_hash
        })
        .cloned()
}

/// Build the pairing URL. The route is first stripped of any existing
/// fragment, especially a legacy `#token=` share fragment.
pub fn pairing_url(route: &str, code: &str, host_id: &str, public_spki: &str) -> Result<String, Error> {
    let der = B64.decode(public_spki).map_err(|_| Error::Unavailable)?;
    let digest = Sha256::digest(&der);
    let key = B64.encode(&digest[..16]);
    let route = route.split('#').next().unwrap_or(route);
    let route = if route.ends_with('/') { route.to_string() } else { format!("{route}/") };
    Ok(format!("{route}#pair={code}&host={host_id}&key={key}"))
}

impl RemoteAuth {
    /// Create a single-use code. The returned plaintext is never stored.
    pub fn create_pairing(
        &self,
        principal: &DevicePrincipal,
        access: Access,
        now: u64,
        policy: RemotePolicy,
    ) -> Result<PairingGrant, Error> {
        if policy.is_off() {
            return Err(Error::PolicyOff);
        }
        let access = if policy.forces_view_only() { Access::ViewOnly } else { access };
        let bytes = random_bytes()?;
        let code = B64.encode(bytes);
        let expires_at = now.saturating_add(PAIRING_TTL_MS);
        let registry = self.registry.write();
        if !live_can_create_pairing(principal, &registry) {
            return Err(Error::NotAuthorized);
        }
        let mut pairing = self.pairing.lock();
        pairing.prune(now);
        pairing.codes.insert(
            secret_hash(&code),
            PairingCode {
                expires_at,
                access: access.clone(),
                consumed: false,
                issuer: principal.signed_device().map(|(id, _, _)| id.to_string()),
            },
        );
        Ok(PairingGrant { code, expires_at, access })
    }

    /// Redeem a pairing code after the caller has proved possession of
    /// `public_spki` by signature. The registry write and the consume mark are
    /// one critical section, so concurrent redemptions cannot create two devices.
    #[allow(clippy::too_many_arguments)]
    pub fn redeem_pairing(
        &self,
        code: &str,
        public_spki: &str,
        name: Option<&str>,
        platform: Option<&str>,
        rate_peer: &str,
        write_peer: SocketAddr,
        write_flags: WriteFlags,
        now: u64,
        policy: RemotePolicy,
    ) -> Result<PairingRedemption, Error> {
        if policy.is_off() {
            return Err(Error::PolicyOff);
        }
        let name = validate_device_field(name, 80)?;
        let platform = validate_device_field(platform, 40)?;
        let mut registry = self.registry.write();
        let mut pairing = self.pairing.lock();
        pairing.prune(now);
        if !pairing.admit_attempt(rate_peer, now) {
            return Err(Error::RateLimited);
        }
        let hash = secret_hash(code);
        if let Some(uncertain) = pairing.uncertain.get(&hash).cloned() {
            if uncertain.device.public_spki != public_spki {
                return Err(Error::WrongKey);
            }
            // The first attempt could not prove whether its post-write error
            // happened before or after the rename. Re-read the durable registry
            // now: only a visible exact device reconciles the redemption. While
            // that remains unknown the burned code fails closed and can never
            // take the fresh-device path again.
            let persisted = DeviceRegistry::load(&self.storage_dir).map_err(|_| Error::Unavailable)?;
            let Some(device) = persisted_redemption(&persisted, &uncertain.device) else {
                return Err(Error::Unavailable);
            };
            if device.revoked {
                return Err(Error::Revoked);
            }
            if matches!(device.approval, Approval::Rejected) {
                return Err(Error::NotApproved);
            }
            *registry = persisted;
            pairing.uncertain.remove(&hash);
            pairing.recovery.insert(
                hash,
                Recovery {
                    device_id: device.id.clone(),
                    public_spki: device.public_spki.clone(),
                    credential: uncertain.credential.clone(),
                    approval_code: uncertain.approval_code.clone(),
                    expires_at: uncertain.expires_at,
                },
            );
            return Ok(PairingRedemption {
                device,
                credential: uncertain.credential,
                approval_code: uncertain.approval_code,
                recovered: true,
            });
        }
        if let Some(recovery) = pairing.recovery.get(&hash) {
            if recovery.public_spki != public_spki {
                return Err(Error::WrongKey);
            }
            let device = registry
                .devices
                .iter()
                .find(|device| device.id == recovery.device_id)
                .cloned()
                .ok_or(Error::InvalidCode)?;
            if device.revoked {
                return Err(Error::Revoked);
            }
            if matches!(device.approval, Approval::Rejected) {
                return Err(Error::NotApproved);
            }
            return Ok(PairingRedemption {
                device,
                credential: recovery.credential.clone(),
                approval_code: recovery.approval_code.clone(),
                recovered: true,
            });
        }
        if !pairing.codes.contains_key(&hash) {
            return Err(Error::InvalidCode);
        }
        let Some(entry) = pairing.codes.get_mut(&hash) else {
            return Err(Error::InvalidCode);
        };
        if entry.expires_at <= now {
            return Err(Error::ExpiredCode);
        }
        if entry.consumed {
            return Err(Error::ConsumedCode);
        }
        if registry.require_approval
            && registry.devices.iter().filter(|device| matches!(device.approval, Approval::Pending)).count()
                >= MAX_PENDING_DEVICES
        {
            return Err(Error::PendingLimit);
        }

        let access = match &entry.access {
            Access::ViewOnly => Access::ViewOnly,
            Access::FullControl => {
                if write_decision_with_policy(write_peer, write_flags, policy, false).is_allowed() {
                    Access::FullControl
                } else {
                    log::info!("Remote pairing grant capped to view-only by write policy");
                    Access::ViewOnly
                }
            }
        };
        let credential = super::registry::Credential::generate().map_err(|_| Error::Unavailable)?;
        let approval_code = if registry.require_approval { Some(six_digits()?) } else { None };
        let approval_code_hash = approval_code.as_deref().map(super::devices::approval_code_hash);
        let device = Device {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            platform,
            first_seen: now,
            last_seen: now,
            // Read now, not when the code was made: the owner may have
            // turned approving off for the issuer since.
            can_approve: super::devices::withholds_approving(entry.issuer.as_deref(), &registry)
                .then_some(false),
            access,
            approval: if registry.require_approval { Approval::Pending } else { Approval::Approved },
            public_spki: public_spki.to_string(),
            credential_hash: credential.hash(),
            revoked: false,
            approval_code_hash,
            origin: super::registry::DeviceOrigin::Paired,
            legacy_device_id: None,
        };
        let mut next = registry.clone();
        next.devices.push(device.clone());
        // An owner-issued code re-admits a key the owner once deleted.
        next.forgotten_keys.retain(|key| key != public_spki);
        if next.save(&self.storage_dir).is_err() {
            // The atomic writer can report an error after its rename has
            // already landed (for example while syncing the parent). Treat a
            // visible post-write device as committed. If reloading cannot
            // prove that outcome, burn this code and remember the exact pending
            // redemption: a later retry may reconcile the same credential, but
            // it can never re-enter the fresh-device path and mint a duplicate.
            match DeviceRegistry::load(&self.storage_dir) {
                Ok(persisted) if persisted_redemption(&persisted, &device).is_some() => {
                    *registry = persisted;
                }
                _ => {
                    entry.consumed = true;
                    pairing.uncertain.insert(
                        hash,
                        UncertainRedemption {
                            device,
                            credential: credential.expose().to_string(),
                            approval_code,
                            expires_at: now.saturating_add(PAIRING_TTL_MS),
                        },
                    );
                    return Err(Error::Unavailable);
                }
            }
        } else {
            *registry = next;
        }
        entry.consumed = true;
        pairing.recovery.insert(
            hash,
            Recovery {
                device_id: device.id.clone(),
                public_spki: public_spki.to_string(),
                credential: credential.expose().to_string(),
                approval_code: approval_code.clone(),
                expires_at: now.saturating_add(PAIRING_TTL_MS),
            },
        );
        log::info!("Remote device paired");
        crate::telemetry::record(crate::telemetry::catalog::TelemetryEvent::DevicePaired);
        Ok(PairingRedemption {
            device,
            credential: credential.expose().to_string(),
            approval_code,
            recovered: false,
        })
    }

    fn add_trust_socket(
        &self,
        connection_id: String,
        principal: DevicePrincipal,
        outbound: OutboundSender,
    ) {
        let outbound = outbound.with_connection_label(connection_id.clone());
        let mut sockets = self.trust_sockets.lock();
        sockets.retain(|socket| socket.outbound.connection_label() != connection_id);
        sockets.push(TrustSocket { principal, outbound });
    }

    fn remove_trust_socket(&self, connection_id: &str) {
        self.trust_sockets
            .lock()
            .retain(|socket| socket.outbound.connection_label() != connection_id);
    }

    /// Copy host-local sockets recorded before this service existed. The
    /// pre-activation entries stay in their own registry for the connection's
    /// life, so a dropped and reopened service can activate them again.
    pub(crate) fn activate_host_local_sockets(&self) {
        let key = auth_cache_key(self.dir());
        let pending = pending_host_local_sockets().read().get(&key).cloned();
        for socket in pending.unwrap_or_default() {
            self.add_trust_socket(
                socket.outbound.connection_label().to_string(),
                socket.principal,
                socket.outbound,
            );
        }
    }

    /// Register a signed `/ws` socket for later pairing notices. Live access is
    /// checked when a notice is emitted; the guard removes the registration
    /// when the connection state drops.
    pub(crate) fn register_trust_socket(
        self: &std::sync::Arc<Self>,
        connection_id: String,
        principal: DevicePrincipal,
        outbound: OutboundSender,
    ) -> Option<TrustSocketRegistration> {
        if matches!(principal, DevicePrincipal::Legacy { .. }) {
            return None;
        }
        self.add_trust_socket(connection_id.clone(), principal, outbound);
        Some(TrustSocketRegistration {
            auth: std::sync::Arc::downgrade(self),
            connection_id,
        })
    }

    fn trust_targets(&self) -> Vec<OutboundSender> {
        self.trust_sockets
            .lock()
            .iter()
            .filter(|socket| match &socket.principal {
                DevicePrincipal::HostLocal { .. } => true,
                DevicePrincipal::Device { device_id, access, approval } => {
                    matches!(access, Access::FullControl)
                        && matches!(approval, Approval::Approved)
                        && self.device(device_id).is_some_and(|device| {
                            matches!(device.access, Access::FullControl)
                                && matches!(device.approval, Approval::Approved)
                                && !device.revoked
                        })
                }
                DevicePrincipal::Legacy { .. } => false,
            })
            .map(|socket| socket.outbound.clone())
            .collect()
    }

    fn enqueue_for_targets(targets: Vec<OutboundSender>, frame: impl Fn() -> Outbound) {
        for outbound in targets {
            let frame = frame();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    let _ = outbound.enqueue(frame).await;
                });
            } else {
                let _ = outbound.try_enqueue(frame);
            }
        }
    }

    /// Send `device.paired` to live approved full-control and host-local
    /// sockets only. The payload never carries the credential, pairing code,
    /// public key, or credential digest. A device with an open request to
    /// make changes pushes "{device} wants to make changes" instead of "New
    /// device paired".
    pub fn emit_device_paired(&self, device: &Device, approval_code: Option<String>, legacy: bool) {
        crate::web::push::events::publish(device_notice(
            device,
            self.host().id.clone(),
            super::principal::normalized_state_dir(&self.storage_dir),
            crate::web::push::events::now(),
        ));
        let payload = serde_json::to_value(DevicePairedEvent {
            device: super::devices::public_device(device),
            approval_code,
            legacy,
        })
        .expect("device paired event serializes");
        let event = SequencedEvent::new(None, 0, "device.paired", payload);
        Self::enqueue_for_targets(self.trust_targets(), move || Outbound::Event(event.clone()));
    }

    /// Send a secret-free device-management event to the same trust recipient
    /// set as `device.paired`.
    pub(crate) fn emit_device_management_event(&self, kind: &'static str, payload: serde_json::Value) {
        let event = SequencedEvent::new(None, 0, kind, payload);
        Self::enqueue_for_targets(self.trust_targets(), move || Outbound::Event(event.clone()));
    }

    /// Queue the typed revocation close on this device's `/ws` sockets only.
    /// Other devices' trust sockets are neither matched nor interrupted.
    pub(crate) async fn close_device_ws_sockets_except(&self, device_id: &str, except: Option<&str>) {
        let frame = axum::extract::ws::CloseFrame {
            code: 4001,
            reason: super::principal::DEVICE_REVOKED_CODE.into(),
        };
        let targets: Vec<OutboundSender> = self
            .trust_sockets
            .lock()
            .iter()
            .filter(|socket| socket.principal.device_id() == device_id)
            .filter(|socket| except != Some(socket.outbound.connection_label()))
            .map(|socket| socket.outbound.clone())
            .collect();
        // Await the queueing itself before the management acknowledgement is
        // built. This is only admission to each connection's FIFO; the writer
        // still owns the wire close handshake.
        for outbound in targets {
            let _ = outbound.enqueue(Outbound::Close(frame.clone())).await;
        }
    }
}

/// The push event for a `device.paired` notice. A change request carries the
/// device's name for the notification body and a per-request id, so a new
/// request after a deny is not dropped as a duplicate of the last one.
pub(crate) fn device_notice(
    device: &Device,
    host_id: String,
    state_dir: std::path::PathBuf,
    created: u64,
) -> crate::web::push::events::Event {
    use crate::web::push::events::{Event, Kind};
    let changes = device.changes_requested();
    Event {
        id: if changes {
            format!("device-changes:{}:{created}", device.id)
        } else {
            format!("device-paired:{}", device.id)
        },
        host_id: Some(host_id),
        state_dir: Some(state_dir),
        chat: None,
        chat_title: changes.then(|| device.name.clone()),
        kind: if changes { Kind::DeviceChangesRequested } else { Kind::DevicePaired },
        created,
        excluded_device: Some(device.id.clone()),
        permission: None,
        end: Default::default(),
    }
}

#[cfg(test)]
#[path = "pairing_tests.rs"]
mod tests;
