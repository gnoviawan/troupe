//! Troupe Connect host link persistence (`<state_dir>/remote/connect.json`)
//! and P-256 `AccountEnrollmentGrant` verification for zero-QR account devices.

use std::fmt;
use std::path::Path;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{Deserialize, Serialize};
use troupe_protocol::ws::AccountEnrollmentGrantClaims;

use crate::web::host_policy::RemotePolicy;

use super::challenge::{valid_spki, verify_signature, Error as ChallengeError};
use super::devices::approval_code_hash;
use super::pairing::{validate_device_field, Error as PairingError};
use super::persistence;
use super::principal::RemoteAuth;
use super::registry::{Access, Approval, Credential, Device, DeviceOrigin};

pub const DEFAULT_CONNECT_URL: &str = "https://connect.usetroupe.dev";
const GRANT_CLOCK_SKEW_MS: u64 = 60_000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectConfigFile {
    pub version: u32,
    pub linked: bool,
    pub connect_url: String,
    #[serde(default)]
    pub issuer_public_spki: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_user_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_login: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_link_token: Option<String>,
    #[serde(default)]
    pub e2ee_only: bool,
    #[serde(default)]
    pub workspace_root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_hostname: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_tunnel_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_hosts: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_hosts: Option<u32>,
}

impl fmt::Debug for ConnectConfigFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectConfigFile")
            .field("linked", &self.linked)
            .field("connect_url", &self.connect_url)
            .field("display_name", &self.display_name)
            .field("github_user_id", &self.github_user_id)
            .field("github_login", &self.github_login)
            .field("e2ee_only", &self.e2ee_only)
            .field("workspace_root", &self.workspace_root)
            .field("managed_hostname", &self.managed_hostname)
            .field("host_link_token", &self.host_link_token.as_ref().map(|_| "<redacted>"))
            .field(
                "managed_tunnel_token",
                &self.managed_tunnel_token.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

pub fn default_workspace_root() -> String {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    std::path::PathBuf::from(home)
        .join("Troupe")
        .to_string_lossy()
        .into_owned()
}

impl Default for ConnectConfigFile {
    fn default() -> Self {
        Self {
            version: 1,
            linked: false,
            connect_url: std::env::var("TROUPE_CONNECT_URL")
                .unwrap_or_else(|_| DEFAULT_CONNECT_URL.to_string()),
            issuer_public_spki: String::new(),
            display_name: None,
            github_user_id: None,
            github_login: None,
            host_link_token: None,
            e2ee_only: false,
            workspace_root: default_workspace_root(),
            managed_hostname: None,
            managed_tunnel_token: None,
            plan: None,
            max_hosts: None,
            active_hosts: None,
        }
    }
}

impl ConnectConfigFile {
    pub fn load_or_default(dir: &Path) -> Self {
        let Ok(remote_dir) = persistence::remote_existing(dir) else {
            return Self::default();
        };
        let path = remote_dir.join("connect.json");
        let mut cfg = persistence::read::<Self>(&path).unwrap_or_default();
        if cfg.workspace_root.trim().is_empty() {
            cfg.workspace_root = default_workspace_root();
        }
        if cfg.connect_url.trim().is_empty() {
            cfg.connect_url = DEFAULT_CONNECT_URL.to_string();
        }
        cfg
    }

    pub fn save(&self, dir: &Path) -> persistence::Result<()> {
        let path = persistence::remote(dir)?.join("connect.json");
        persistence::write(&path, self, false)
    }
}

pub(crate) struct ConnectEnrollment {
    pub(crate) device: Device,
    pub(crate) credential: String,
    pub(crate) approval_code: Option<String>,
    pub(crate) created: bool,
}

fn random_approval_code() -> Result<String, PairingError> {
    let mut bytes = [0u8; 4];
    getrandom::getrandom(&mut bytes).map_err(|_| PairingError::Unavailable)?;
    let num = u32::from_le_bytes(bytes) % 1_000_000;
    Ok(format!("{num:06}"))
}

/// Verify `<base64url(claims)>.<base64url(sig)>` signed by the host's pinned
/// Troupe Connect `issuer_public_spki` for the linked `github_user_id`.
pub fn verify_connect_grant_claims(
    config: &ConnectConfigFile,
    expected_host_id: &str,
    expected_device_spki: &str,
    grant_token: &str,
    now_ms: u64,
) -> Result<AccountEnrollmentGrantClaims, ChallengeError> {
    if !config.linked || config.issuer_public_spki.is_empty() {
        return Err(ChallengeError::InvalidSecret);
    }
    let linked_user_id = config.github_user_id.ok_or(ChallengeError::InvalidSecret)?;
    let (encoded_claims, encoded_sig) = grant_token
        .split_once('.')
        .ok_or(ChallengeError::InvalidSecret)?;
    if encoded_claims.is_empty() || encoded_sig.is_empty() {
        return Err(ChallengeError::InvalidSecret);
    }

    let issuer_key = valid_spki(&config.issuer_public_spki)?;
    let sig_bytes = B64
        .decode(encoded_sig)
        .map_err(|_| ChallengeError::InvalidSignature)?;
    if sig_bytes.len() != 64 {
        return Err(ChallengeError::InvalidSignature);
    }
    let transcript = format!("troupe-connect-grant-v1\n{encoded_claims}");
    verify_signature(&issuer_key, &transcript, &sig_bytes)?;

    let claim_bytes = B64
        .decode(encoded_claims)
        .map_err(|_| ChallengeError::InvalidSecret)?;
    let claims: AccountEnrollmentGrantClaims =
        serde_json::from_slice(&claim_bytes).map_err(|_| ChallengeError::InvalidSecret)?;

    if claims.version != 1
        || claims.host_id != expected_host_id
        || claims.github_user_id != linked_user_id
        || claims.device_public_spki != expected_device_spki
    {
        return Err(ChallengeError::InvalidSecret);
    }
    if now_ms > claims.expires_at_ms || claims.issued_at_ms > now_ms.saturating_add(GRANT_CLOCK_SKEW_MS)
    {
        return Err(ChallengeError::Expired);
    }
    Ok(claims)
}

impl RemoteAuth {
    pub(crate) fn enroll_connect_device(
        &self,
        public_spki: &str,
        name: Option<&str>,
        platform: Option<&str>,
        access_ceiling: Access,
        now: u64,
        policy: RemotePolicy,
    ) -> Result<ConnectEnrollment, PairingError> {
        if policy.is_off() {
            return Err(PairingError::PolicyOff);
        }
        let access = if policy.forces_view_only() {
            Access::ViewOnly
        } else {
            access_ceiling
        };
        let device_name = match name {
            Some(v) => validate_device_field(Some(v), 80)?,
            None => "Troupe Connect device".to_string(),
        };
        let device_platform = match platform {
            Some(v) => validate_device_field(Some(v), 40)?,
            None => "web".to_string(),
        };

        let mut registry = self.registry.write();
        if let Some(index) = registry
            .devices
            .iter()
            .position(|d| d.public_spki == public_spki && d.origin != DeviceOrigin::Compat)
        {
            if registry.devices[index].revoked {
                return Err(PairingError::Revoked);
            }
            if matches!(registry.devices[index].approval, Approval::Rejected) {
                return Err(PairingError::NotApproved);
            }
            let credential = Credential::generate().map_err(|_| PairingError::Unavailable)?;
            let mut next = registry.clone();
            let existing = &mut next.devices[index];
            existing.last_seen = now;
            existing.credential_hash = credential.hash();
            if access == Access::ViewOnly {
                existing.access = Access::ViewOnly;
            }
            let approval_code = if matches!(existing.approval, Approval::Pending) {
                let code = random_approval_code()?;
                existing.approval_code_hash = Some(approval_code_hash(&code));
                Some(code)
            } else {
                None
            };
            let updated = existing.clone();
            next.save(&self.storage_dir)
                .map_err(|_| PairingError::Unavailable)?;
            *registry = next;
            return Ok(ConnectEnrollment {
                device: updated,
                credential: credential.expose().to_string(),
                approval_code,
                created: false,
            });
        }

        let credential = Credential::generate().map_err(|_| PairingError::Unavailable)?;
        let (approval, approval_code, code_hash) = if registry.require_approval {
            let code = random_approval_code()?;
            let hash = approval_code_hash(&code);
            (Approval::Pending, Some(code), Some(hash))
        } else {
            (Approval::Approved, None, None)
        };
        let device = Device {
            id: uuid::Uuid::new_v4().to_string(),
            name: device_name,
            platform: device_platform,
            first_seen: now,
            last_seen: now,
            access,
            approval,
            public_spki: public_spki.to_string(),
            credential_hash: credential.hash(),
            revoked: false,
            approval_code_hash: code_hash,
            origin: DeviceOrigin::Connect,
        };
        let mut next = registry.clone();
        next.devices.push(device.clone());
        next.save(&self.storage_dir)
            .map_err(|_| PairingError::Unavailable)?;
        *registry = next;
        log::info!("Troupe Connect account device enrolled");
        Ok(ConnectEnrollment {
            device,
            credential: credential.expose().to_string(),
            approval_code,
            created: true,
        })
    }
}

#[cfg(test)]
#[path = "connect_grant_tests.rs"]
mod tests;
