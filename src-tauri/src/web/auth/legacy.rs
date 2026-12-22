//! Silent migration of shared-token clients into per-device credentials.

use std::net::SocketAddr;

use crate::web::capabilities::{write_decision_with_policy, WriteFlags};
use crate::web::host_policy::RemotePolicy;

use super::pairing::{validate_device_field, Error};
use super::principal::RemoteAuth;
use super::registry::{Access, Approval, Credential, Device, DeviceOrigin, DeviceRegistry};

pub(crate) struct LegacyEnrollment {
    pub(crate) device: Device,
    pub(crate) credential: Option<String>,
    pub(crate) created: bool,
}

pub(crate) struct CompatEnrollment {
    pub(crate) credential: String,
}

/// The ceiling the bearer token or an owner grant gives this peer: exactly
/// what the shared write predicate would allow the plain token connection it
/// replaces. A `proxied` upgrade never counts as loopback, even when the
/// caller passed the transport peer (a same-host tunnel forwards from
/// 127.0.0.1), because this ceiling is saved with the device.
pub(crate) fn token_access(peer: SocketAddr, flags: WriteFlags, policy: RemotePolicy, proxied: bool) -> Access {
    let peer = if proxied && peer.ip().is_loopback() {
        SocketAddr::from(([0, 0, 0, 0], peer.port()))
    } else {
        peer
    };
    if write_decision_with_policy(peer, flags, policy, false).is_allowed() {
        Access::FullControl
    } else {
        Access::ViewOnly
    }
}

fn optional_device_field(value: Option<&str>, limit: usize, fallback: &str) -> Result<String, Error> {
    match value {
        Some(value) => validate_device_field(Some(value), limit),
        None => Ok(fallback.to_string()),
    }
}

fn persist_replacement(
    registry: &mut DeviceRegistry,
    dir: &std::path::Path,
    next: DeviceRegistry,
) -> Result<(), Error> {
    if next.save(dir).is_ok() {
        *registry = next;
        return Ok(());
    }
    let persisted = DeviceRegistry::load(dir).map_err(|_| Error::Unavailable)?;
    if persisted.devices == next.devices {
        *registry = persisted;
        Ok(())
    } else {
        Err(Error::Unavailable)
    }
}

impl RemoteAuth {
    /// Enroll a signed holder of the legacy bearer token, or reuse the device
    /// already bound to exactly this key. Key proof is the only reuse
    /// authority: an existing device's `legacy_device_id` is never mutated on
    /// key reuse, while a newly enrolled device binds the validated legacy
    /// browser `deviceId` presented at enrollment so store partition migration
    /// only ever copies that device's own legacy partition.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enroll_legacy_device(
        &self,
        public_spki: &str,
        name: Option<&str>,
        platform: Option<&str>,
        legacy_device_id: Option<&str>,
        access: Access,
        now: u64,
        policy: RemotePolicy,
    ) -> Result<LegacyEnrollment, Error> {
        if policy.is_off() {
            return Err(Error::PolicyOff);
        }
        let access = if policy.forces_view_only() { Access::ViewOnly } else { access };
        let name = optional_device_field(name, 80, "Legacy device")?;
        let platform = optional_device_field(platform, 40, "unknown")?;
        let recorded_legacy_id = legacy_device_id
            .filter(|id| *id != "pending-signed-device")
            .filter(|id| crate::web::store::is_valid_legacy_device_id(id))
            .map(str::to_string);
        let mut registry = self.registry.write();
        if registry.is_forgotten_key(public_spki) {
            return Err(Error::Revoked);
        }
        if let Some(index) = registry
            .devices
            .iter()
            .position(|device| device.public_spki == public_spki && device.origin != DeviceOrigin::Compat)
        {
            if registry.devices[index].revoked {
                return Err(Error::Revoked);
            }
            if matches!(registry.devices[index].approval, Approval::Rejected) {
                return Err(Error::NotApproved);
            }
            let mut next = registry.clone();
            let device = &mut next.devices[index];
            device.last_seen = now;
            if access == Access::ViewOnly {
                device.access = Access::ViewOnly;
            }
            device.approval = Approval::Approved;
            device.approval_code_hash = None;
            let device = device.clone();
            persist_replacement(&mut registry, self.dir(), next)?;
            log::info!("Remote legacy token enrollment reused a proven device key");
            return Ok(LegacyEnrollment { device, credential: None, created: false });
        }

        let credential = Credential::generate().map_err(|_| Error::Unavailable)?;
        let device = Device {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            platform,
            first_seen: now,
            last_seen: now,
            can_approve: access == Access::FullControl,
            access,
            approval: Approval::Approved,
            public_spki: public_spki.to_string(),
            credential_hash: credential.hash(),
            revoked: false,
            approval_code_hash: None,
            origin: DeviceOrigin::LegacyEnrolled,
            legacy_device_id: recorded_legacy_id,
        };
        let mut next = registry.clone();
        next.devices.push(device.clone());
        persist_replacement(&mut registry, self.dir(), next)?;
        log::info!("Remote legacy token enrolled a device");
        Ok(LegacyEnrollment {
            device,
            credential: Some(credential.expose().to_string()),
            created: true,
        })
    }

    /// Enroll or refresh the unverified compatibility record a v1 client claims.
    /// A collision with a real device is a no-op rather than a takeover; the
    /// caller still authenticates that socket by the shared token alone.
    pub(crate) fn enroll_compat_device(
        &self,
        device_id: &str,
        access: Access,
        now: u64,
        policy: RemotePolicy,
    ) -> Result<Option<CompatEnrollment>, Error> {
        if policy.is_off() {
            return Err(Error::PolicyOff);
        }
        let access = if policy.forces_view_only() { Access::ViewOnly } else { access };
        let credential = Credential::generate().map_err(|_| Error::Unavailable)?;
        let mut registry = self.registry.write();
        if registry.is_forgotten_compat_id(device_id) {
            return Err(Error::Revoked);
        }
        if let Some(index) = registry.devices.iter().position(|device| device.id == device_id) {
            if registry.devices[index].origin != DeviceOrigin::Compat {
                log::warn!("Legacy token client claimed an existing signed device id; compat enrollment refused");
                return Ok(None);
            }
            if registry.devices[index].revoked {
                return Err(Error::Revoked);
            }
            let mut next = registry.clone();
            let device = &mut next.devices[index];
            device.last_seen = now;
            if access == Access::ViewOnly {
                device.access = Access::ViewOnly;
            }
            device.credential_hash = credential.hash();
            persist_replacement(&mut registry, self.dir(), next)?;
            return Ok(Some(CompatEnrollment { credential: credential.expose().to_string() }));
        }

        let device = Device {
            id: device_id.to_string(),
            name: "Legacy device".to_string(),
            platform: "unknown".to_string(),
            first_seen: now,
            last_seen: now,
            can_approve: access == Access::FullControl,
            access,
            approval: Approval::Approved,
            public_spki: String::new(),
            credential_hash: credential.hash(),
            revoked: false,
            approval_code_hash: None,
            origin: DeviceOrigin::Compat,
            legacy_device_id: None,
        };
        let mut next = registry.clone();
        next.devices.push(device);
        persist_replacement(&mut registry, self.dir(), next)?;
        Ok(Some(CompatEnrollment { credential: credential.expose().to_string() }))
    }
}
