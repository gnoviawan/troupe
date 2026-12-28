use std::path::{Path, PathBuf};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::{Serialize, Deserialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use super::persistence::{self, Error, Result};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access { ViewOnly, FullControl }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Approval { Pending, Approved, Rejected }
/// How a device entered the registry. Files written before this field existed
/// contain only pairing devices, so deserialization defaults to `Paired`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceOrigin {
    #[default]
    Paired,
    LegacyEnrolled,
    Connect,
    Compat,
}
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String, pub name: String, pub platform: String,
    pub first_seen: u64, pub last_seen: u64, pub access: Access, pub approval: Approval,
    pub public_spki: String, pub credential_hash: String, pub revoked: bool,
    /// Owner preference for answering permission requests. `None` is unset
    /// and follows access: an approved full-control device may approve, and
    /// a view-only device may not. `Some(false)` is an explicit off that
    /// survives a later promotion to full control. `Some(true)` is explicit on.
    /// Missing on older registries, which migrate to unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_approve: Option<bool>,
    /// Hash of the six-digit comparison code. On a `Pending` device it is the
    /// enrollment approval code. On an `Approved` view-only device it is an
    /// open "wants to make changes" request (see [`Device::changes_requested`]);
    /// approving or declining that request clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_code_hash: Option<String>,
    #[serde(default)]
    pub origin: DeviceOrigin,
    /// Legacy browser `deviceId` presented when this device enrolled with the
    /// legacy shared token. Bound server-side at enrollment and immutable once
    /// recorded so `store_migrate_legacy_device` only ever migrates this
    /// device's own legacy partition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_device_id: Option<String>,
}
impl<'de> Deserialize<'de> for Device {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct DeviceFile {
            id: String,
            name: String,
            platform: String,
            first_seen: u64,
            last_seen: u64,
            access: Access,
            approval: Approval,
            public_spki: String,
            credential_hash: String,
            revoked: bool,
            /// Absent on registries written before this preference existed.
            /// Those rows migrate to unset, so approving follows access.
            /// An explicit true or false is the owner's choice and is kept.
            #[serde(default)]
            can_approve: Option<bool>,
            #[serde(default)]
            approval_code_hash: Option<String>,
            #[serde(default)]
            origin: DeviceOrigin,
            #[serde(default)]
            legacy_device_id: Option<String>,
        }

        let raw = DeviceFile::deserialize(deserializer)?;
        Ok(Self {
            id: raw.id,
            name: raw.name,
            platform: raw.platform,
            first_seen: raw.first_seen,
            last_seen: raw.last_seen,
            access: raw.access,
            approval: raw.approval,
            public_spki: raw.public_spki,
            credential_hash: raw.credential_hash,
            revoked: raw.revoked,
            can_approve: raw.can_approve,
            approval_code_hash: raw.approval_code_hash,
            origin: raw.origin,
            legacy_device_id: raw.legacy_device_id,
        })
    }
}

impl Device {
    /// Whether the device may approve right now. An unset preference follows
    /// access. An explicit off does not, even after a promotion to full control.
    pub fn may_approve(&self) -> bool {
        self.can_approve.unwrap_or(true)
            && !self.revoked
            && matches!(self.approval, Approval::Approved)
            && matches!(self.access, Access::FullControl)
    }

    /// An approved, view-only, non-revoked device whose request to make
    /// changes waits for the owner's approval.
    pub fn changes_requested(&self) -> bool {
        !self.revoked
            && matches!(self.approval, Approval::Approved)
            && matches!(self.access, Access::ViewOnly)
            && self.approval_code_hash.is_some()
    }

    /// An approved, view-only, non-revoked Troupe Connect device with no open
    /// request: it may ask to make changes (`devices.request_changes`).
    pub fn can_request_changes(&self) -> bool {
        !self.revoked
            && matches!(self.approval, Approval::Approved)
            && matches!(self.access, Access::ViewOnly)
            && matches!(self.origin, DeviceOrigin::Connect)
            && self.approval_code_hash.is_none()
    }

    /// Whether this row holds one of the shared approval slots: a device
    /// waiting for enrollment approval or for approval to make changes.
    pub fn awaits_owner(&self) -> bool {
        matches!(self.approval, Approval::Pending) || self.changes_requested()
    }
}
impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Device([REDACTED])") }
}
pub struct Credential(String);
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Credential([REDACTED])") }
}
impl Credential {
    pub fn generate() -> Result<Self> {
        let mut bytes = [0; 32];
        getrandom::getrandom(&mut bytes).map_err(|_| Error::Crypto)?;
        Ok(Self(B64.encode(bytes)))
    }
    pub fn expose(&self) -> &str { &self.0 }
    pub fn hash(&self) -> String { B64.encode(Sha256::digest(self.0.as_bytes())) }
    pub fn verify(secret: &str, hash: &str) -> bool {
        let Ok(expected) = B64.decode(hash) else { return false; };
        Sha256::digest(secret.as_bytes()).as_slice().ct_eq(&expected).into()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicDevice {
    pub id: String, pub name: String, pub platform: String, pub first_seen: u64,
    pub last_seen: u64, pub access: Access, pub approval: Approval, pub revoked: bool,
    pub origin: DeviceOrigin, pub compat: bool, pub requires_token_rotation: bool,
    #[serde(default)]
    pub can_approve: bool,
    #[serde(default)]
    pub changes_requested: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRegistry {
    pub version: u32,
    pub require_approval: bool,
    #[serde(default)]
    pub host_id: String,
    pub identity_generation: u64,
    pub devices: Vec<Device>,
    /// Ids of Troupe Connect devices that enrolled view-only only because the
    /// access ceiling (remote writes or policy) was view-only then, while
    /// approval was not required. The owner never chose their access, so a
    /// later freshly verified owner grant may raise them to the ceiling. Any
    /// owner decision about the device removes its id. A registry written
    /// before this field existed holds none: every older view-only device
    /// counts as owner-settled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ceiling_capped_devices: Vec<String>,
    /// Keys of signed devices the owner deleted. Deleting a record must not
    /// re-admit its key: Troupe Connect and legacy-token enrollment refuse a
    /// listed key exactly as they refuse a revoked row. Only an owner-issued
    /// pairing code admits it again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forgotten_keys: Vec<String>,
    /// Ids of deleted compatibility (v1 shared-token) devices, refused by
    /// compat enrollment for the same reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forgotten_compat_ids: Vec<String>,
}
/// "Ask before a new device joins" on a new install: the host's first start
/// writes its registry with this ([`DeviceRegistry::seed_new_install`]), so
/// signing in with the owner's GitHub alone does not let a device in. A
/// registry already on disk keeps the owner's saved choice (the field is always
/// written). [`DeviceRegistry::default`] stays the empty in-memory registry.
pub const NEW_INSTALL_REQUIRES_APPROVAL: bool = true;

/// State dirs whose first-start seed failed: remote auth seeds them again before it loads
/// the registry ([`DeviceRegistry::seed_pending`]), so a storage fault at first start never
/// leaves a registry that `load` created with approval off.
static UNSEEDED: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::const_mutex(Vec::new());

/// How far behind a device's `last_seen` may fall before a reconnect writes it again.
pub const LAST_SEEN_RESOLUTION_MS: u64 = 60_000;

impl Default for DeviceRegistry {
    fn default() -> Self {
        Self { host_id: String::new(), version: 1, require_approval: false, identity_generation: 0, devices: vec![], ceiling_capped_devices: vec![], forgotten_keys: vec![], forgotten_compat_ids: vec![] }
    }
}
impl DeviceRegistry {
    fn for_identity_generation(mut self, generation: u64, host_id: &str) -> Self {
        if self.identity_generation != generation || self.host_id != host_id {
            self.devices.clear();
            self.ceiling_capped_devices.clear();
            self.forgotten_keys.clear();
            self.forgotten_compat_ids.clear();
            self.host_id = host_id.to_string();
            self.identity_generation = generation;
        }
        self
    }

    fn read(path: &Path, generation: u64, host_id: &str) -> Result<Self> {
        let registry = persistence::read::<Self>(path)?;
        let changed = registry.identity_generation != generation || registry.host_id != host_id;
        let registry = registry.for_identity_generation(generation, host_id);
        if changed { persistence::write(path, &registry, false)?; }
        Ok(registry)
    }

    /// A host's first start: write its registry with "Ask before a new device
    /// joins" on ([`NEW_INSTALL_REQUIRES_APPROVAL`]). An existing registry is
    /// left as it is. Returns whether this wrote one. A failure is remembered
    /// until a later seed of `dir` succeeds.
    pub fn seed_new_install(dir: &Path) -> Result<bool> {
        let result = Self::write_seed(dir);
        let key = super::principal::normalized_state_dir(dir);
        let mut unseeded = UNSEEDED.lock();
        unseeded.retain(|known| *known != key);
        if result.is_err() {
            unseeded.push(key);
        }
        result
    }

    /// Whether the first-start seed of this (normalized) state dir failed and was not redone.
    pub(super) fn seed_pending(normalized_dir: &Path) -> bool {
        UNSEEDED.lock().iter().any(|known| known == normalized_dir)
    }

    fn write_seed(dir: &Path) -> Result<bool> {
        let path = persistence::remote(dir)?.join("devices.json");
        if path.exists() {
            return Ok(false);
        }
        let identity = super::principal::open_host_identity(dir)?;
        let value = Self {
            host_id: identity.id,
            identity_generation: identity.generation,
            require_approval: NEW_INSTALL_REQUIRES_APPROVAL,
            ..Self::default()
        };
        match persistence::write(&path, &value, true) {
            Ok(()) => Ok(true),
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let identity = super::identity::HostIdentity::load_or_create(dir, "Host")?;
        let generation = identity.generation;
        let host_id = identity.id.as_str();
        let path = persistence::remote(dir)?.join("devices.json");
        match persistence::read::<Self>(&path) {
            Ok(_) => Self::read(&path, generation, host_id),
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                let value = Self { host_id: host_id.to_string(), identity_generation: generation, ..Self::default() };
                match persistence::write(&path, &value, true) {
                    Ok(()) => Ok(value),
                    Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        Self::read(&path, generation, host_id)
                    }
                    Err(e) => Err(e),
                }
            },
            Err(e) => Err(e),
        }
    }
    /// Read the durable registry without creating missing identity/registry
    /// files and without writing back an identity-generation invalidation.
    /// The generation projection still clears devices in memory, exactly as
    /// [`Self::load`], so callers never trust devices from a prior host
    /// identity generation.
    pub fn load_existing(dir: &Path) -> Result<Self> {
        let identity = super::identity::HostIdentity::load_existing(dir)?;
        let path = persistence::remote_existing(dir)?.join("devices.json");
        let registry = persistence::read::<Self>(&path)?;
        Ok(registry.for_identity_generation(identity.generation, identity.id.as_str()))
    }

    pub fn save(&self, dir: &Path) -> Result<()> { persistence::write(&persistence::remote(dir)?.join("devices.json"), self, false) }
    fn change(&mut self, dir: &Path, edit: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let mut next = self.clone();
        edit(&mut next)?;
        match next.save(dir) {
            Ok(()) => {
                *self = next;
                Ok(())
            }
            Err(error) => {
                // `save` can fail after its rename already committed the new
                // registry (the directory sync is fallible). Re-read the
                // durable file before answering: when it carries exactly this
                // mutation the operation committed and memory must match it;
                // otherwise memory still converges to the durable state while
                // the caller receives the original failure.
                if let Ok(persisted) = Self::load(dir) {
                    let committed = serde_json::to_value(&persisted).ok() == serde_json::to_value(&next).ok();
                    *self = persisted;
                    if committed {
                        return Ok(());
                    }
                }
                Err(error)
            }
        }
    }
    pub fn upsert(&mut self, dir: &Path, device: Device) -> Result<()> {
        self.change(dir, |s| { s.devices.retain(|d| d.id != device.id); s.devices.push(device); Ok(()) })
    }
    pub fn revoke(&mut self, dir: &Path, id: &str) -> Result<()> {
        self.change(dir, |s| { s.device(id)?.revoked = true; s.settle_ceiling_cap(id); Ok(()) })
    }
    /// Undo a revocation. The device comes back view-only so a restore never
    /// hands out more than the owner then chooses to raise it to.
    pub fn restore(&mut self, dir: &Path, id: &str) -> Result<()> {
        self.change(dir, |s| {
            let d = s.device(id)?;
            d.revoked = false;
            d.access = Access::ViewOnly;
            d.approval_code_hash = None;
            s.settle_ceiling_cap(id);
            Ok(())
        })
    }
    /// Delete a device's record and keep a tombstone of its key, so the
    /// deleted device cannot enroll itself again.
    pub fn forget(&mut self, dir: &Path, id: &str) -> Result<()> {
        self.change(dir, |s| {
            let d = s.device(id)?;
            if matches!(d.origin, DeviceOrigin::Compat) {
                let compat_id = d.id.clone();
                if !s.forgotten_compat_ids.contains(&compat_id) {
                    s.forgotten_compat_ids.push(compat_id);
                }
            } else if !d.public_spki.is_empty() {
                let key = d.public_spki.clone();
                if !s.forgotten_keys.contains(&key) {
                    s.forgotten_keys.push(key);
                }
            }
            s.devices.retain(|d| d.id != id);
            s.settle_ceiling_cap(id);
            Ok(())
        })
    }
    pub fn approve(&mut self, dir: &Path, id: &str, access: Access) -> Result<()> {
        self.approve_with(dir, id, access, false)
    }
    /// [`Self::approve`]; `withhold` also stores approving explicitly off, in
    /// the same write.
    pub(super) fn approve_with(&mut self, dir: &Path, id: &str, access: Access, withhold: bool) -> Result<()> {
        self.change(dir, |s| {
            let d = s.device(id)?;
            if withhold {
                d.can_approve = Some(false);
            }
            d.approval = Approval::Approved;
            d.access = access;
            d.approval_code_hash = None;
            s.settle_ceiling_cap(id);
            Ok(())
        })
    }
    /// [`Self::set_access_with`], leaving approving as it is.
    #[cfg(test)]
    pub fn set_access(&mut self, dir: &Path, id: &str, access: Access) -> Result<()> {
        self.set_access_with(dir, id, access, false)
    }
    /// Change the access of an already-registered device. Approval state,
    /// revocation and credentials are untouched; callers check those first.
    /// `withhold` also stores approving explicitly off, in the same write.
    pub(super) fn set_access_with(&mut self, dir: &Path, id: &str, access: Access, withhold: bool) -> Result<()> {
        // Any access change settles an open request to make changes.
        self.change(dir, |s| {
            let d = s.device(id)?;
            if withhold {
                d.can_approve = Some(false);
            }
            d.access = access;
            if matches!(d.approval, Approval::Approved) {
                d.approval_code_hash = None;
            }
            s.settle_ceiling_cap(id);
            Ok(())
        })
    }
    /// Open (`Some(hash)`) or close (`None`) an approved device's request to
    /// make changes. Approval state and access are untouched.
    /// Closing a request is the owner declining it, an owner decision.
    pub fn set_change_request(&mut self, dir: &Path, id: &str, code_hash: Option<String>) -> Result<()> {
        self.change(dir, |s| {
            let closing = code_hash.is_none();
            s.device(id)?.approval_code_hash = code_hash;
            if closing {
                s.settle_ceiling_cap(id);
            }
            Ok(())
        })
    }
    /// Change whether a device may answer permission requests. This is an
    /// owner preference independent of access; enforcement still requires
    /// approved full-control access, so a view-only device never approves.
    pub fn set_can_approve(&mut self, dir: &Path, id: &str, can_approve: bool) -> Result<()> {
        self.change(dir, |s| { s.device(id)?.can_approve = Some(can_approve); Ok(()) })
    }

    /// Change "Require approval for new devices", reconciled like every other
    /// registry write when the directory sync fails after the rename.
    pub fn set_require_approval(&mut self, dir: &Path, require: bool) -> Result<()> {
        self.change(dir, |s| { s.require_approval = require; Ok(()) })
    }
    /// The owner decided this device's access: it no longer follows the ceiling.
    fn settle_ceiling_cap(&mut self, id: &str) {
        self.ceiling_capped_devices.retain(|known| known != id);
    }
    pub fn reject(&mut self, dir: &Path, id: &str) -> Result<()> {
        self.change(dir, |s| {
            let d = s.device(id)?;
            d.approval = Approval::Rejected;
            d.approval_code_hash = None;
            s.settle_ceiling_cap(id);
            Ok(())
        })
    }
    /// A device authenticated at `time`: move its `last_seen` there, which the Devices list
    /// groups by ("not seen in 30 days"). Writes only once the stored time is
    /// [`LAST_SEEN_RESOLUTION_MS`] old, so a device that reconnects often doesn't rewrite the
    /// registry each time. Returns whether it wrote.
    pub fn touch_last_seen(&mut self, dir: &Path, id: &str, time: u64) -> Result<bool> {
        if time.saturating_sub(self.device(id)?.last_seen) < LAST_SEEN_RESOLUTION_MS {
            return Ok(false);
        }
        self.change(dir, |s| { s.device(id)?.last_seen = time; Ok(()) })?;
        Ok(true)
    }
    pub fn is_forgotten_key(&self, public_spki: &str) -> bool {
        self.forgotten_keys.iter().any(|key| key == public_spki)
    }
    pub fn is_forgotten_compat_id(&self, id: &str) -> bool {
        self.forgotten_compat_ids.iter().any(|known| known == id)
    }
    fn device(&mut self, id: &str) -> Result<&mut Device> { self.devices.iter_mut().find(|d| d.id == id).ok_or(Error::MissingDevice) }
    pub fn list_public(&self) -> Vec<PublicDevice> {
        self.devices.iter().map(|d| {
            let compat = matches!(d.origin, DeviceOrigin::Compat);
            PublicDevice { id: d.id.clone(), name: d.name.clone(), platform: d.platform.clone(), first_seen: d.first_seen, last_seen: d.last_seen, access: d.access.clone(), approval: d.approval.clone(), revoked: d.revoked, origin: d.origin, compat, requires_token_rotation: compat, can_approve: d.may_approve(), changes_requested: d.changes_requested() }
        }).collect()
    }
}
#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
