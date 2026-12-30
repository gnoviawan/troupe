use std::path::Path;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use serde::{Deserialize, Serialize};

use super::{
    persistence::{self, Error, Result},
    registry::DeviceRegistry,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostIdentity {
    pub version: u32,
    pub id: String,
    pub private_pkcs8: String,
    pub public_spki: String,
    pub display_name: String,
    pub generation: u64,
}

impl std::fmt::Debug for HostIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostIdentity([REDACTED])")
    }
}

/// The name every identity before #2840 H1 was created with. A host that
/// still carries it takes its Connect name (or the OS hostname) on next open.
pub const LEGACY_DEFAULT_NAME: &str = "Troupe";

/// The most characters a computer name keeps (the same cap Connect applies).
pub const MAX_DISPLAY_NAME_CHARS: usize = 64;

/// A computer name as stored: trimmed, control characters removed, at most
/// [`MAX_DISPLAY_NAME_CHARS`] characters. `None` when nothing is left.
#[must_use]
pub fn clean_display_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_DISPLAY_NAME_CHARS)
        .collect();
    let cleaned = cleaned.trim_end().to_string();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Sidecar lock that serializes identity read-modify-writes across processes
/// (#2852 review): an offline `devices reset` and a CLI link rename must not
/// interleave, or the rename would write back the keys the reset replaced.
/// The data file is replaced by rename, so the lock lives in its own file.
const IDENTITY_LOCK_FILE: &str = "identity.json.lock";

/// Hold the identity lock until the returned file is dropped. Blocks while
/// another process (or handle) holds it.
fn lock_identity(remote: &Path) -> Result<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(remote.join(IDENTITY_LOCK_FILE))?;
    file.lock()?;
    Ok(file)
}

impl HostIdentity {
    fn generate(name: &str, generation: u64, id: String) -> Result<Self> {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .map_err(|_| Error::Crypto)?;
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .map_err(|_| Error::Crypto)?;
        Ok(Self {
            version: 1,
            id,
            private_pkcs8: B64.encode(pkcs8.as_ref()),
            public_spki: B64.encode(Self::spki_der(key.public_key().as_ref())),
            display_name: name.into(),
            generation,
        })
    }

    fn spki_der(public_key: &[u8]) -> Vec<u8> {
        // DER SubjectPublicKeyInfo prefix for id-ecPublicKey / prime256v1.
        let mut spki = vec![
            0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01,
            0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
        ];
        spki.extend_from_slice(public_key);
        spki
    }

    fn validate_key_material(&self) -> Result<()> {
        if self.private_pkcs8.is_empty() || self.public_spki.is_empty() {
            return Err(Error::Corrupt);
        }
        let pkcs8 = B64.decode(self.private_pkcs8.as_bytes()).map_err(|_| Error::Corrupt)?;
        let stored_spki = B64.decode(self.public_spki.as_bytes()).map_err(|_| Error::Corrupt)?;
        if pkcs8.is_empty() || stored_spki.is_empty() {
            return Err(Error::Corrupt);
        }
        let key = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &pkcs8,
            &SystemRandom::new(),
        )
        .map_err(|_| Error::Corrupt)?;
        if Self::spki_der(key.public_key().as_ref()) != stored_spki {
            return Err(Error::Corrupt);
        }
        Ok(())
    }

    fn read_validated(path: &Path) -> Result<Self> {
        let value = persistence::read::<Self>(path)?;
        value.validate_key_material()?;
        Ok(value)
    }

    fn read_first_boot_winner(path: &Path) -> Result<Self> {
        Self::read_validated(path)
    }

    pub fn load_or_create(dir: &Path, default_name: &str) -> Result<Self> {
        let path = persistence::remote(dir)?.join("identity.json");
        match Self::read_validated(&path) {
            Ok(value) => Ok(value),
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                let value = Self::generate(default_name, 1, uuid::Uuid::new_v4().to_string())?;
                match persistence::write(&path, &value, true) {
                    Ok(()) => {
                        log::info!("Remote host identity created");
                        Ok(value)
                    }
                    Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        Self::read_first_boot_winner(&path)
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    }

    /// Read the durable identity without creating or repairing anything.
    /// Offline read-only consumers use this so a list operation never writes
    /// remote state.
    pub fn load_existing(dir: &Path) -> Result<Self> {
        let path = persistence::remote_existing(dir)?.join("identity.json");
        Self::read_validated(&path)
    }

    /// Give this computer a new display name (one name per computer, #2840
    /// H1). Only `display_name` changes: the id, keys and generation stay, so
    /// paired devices keep trusting the host. An empty name is refused.
    pub fn rename(dir: &Path, name: &str) -> Result<Self> {
        let name = clean_display_name(name).ok_or(Error::Corrupt)?;
        let remote = persistence::remote(dir)?;
        let _guard = lock_identity(&remote)?;
        let path = remote.join("identity.json");
        let mut value = Self::read_validated(&path)?;
        if value.display_name == name {
            return Ok(value);
        }
        value.display_name = name;
        persistence::write(&path, &value, false)?;
        log::info!("Remote host identity renamed");
        Ok(value)
    }

    pub fn reset(dir: &Path) -> Result<Self> {
        let remote = persistence::remote(dir)?;
        let _guard = lock_identity(&remote)?;
        let path = remote.join("identity.json");
        let old = Self::read_validated(&path)?;
        let value = Self::generate(
            &old.display_name,
            old.generation.checked_add(1).ok_or(Error::Corrupt)?,
            old.id.clone(),
        )?;
        let old_registry = DeviceRegistry::load(dir)?;
        persistence::write(&path, &value, false)?;
        let registry = DeviceRegistry {
            require_approval: old_registry.require_approval,
            host_id: value.id.clone(),
            identity_generation: value.generation,
            ..DeviceRegistry::default()
        };
        registry.save(dir)?;
        log::info!("Remote host identity reset");
        Ok(value)
    }
}

#[cfg(test)]
#[path = "identity_tests.rs"]
mod tests;
