//! Troupe Connect host link persistence (`<state_dir>/remote/connect.json`)
//! and P-256 `AccountEnrollmentGrant` verification for zero-QR account devices.

use std::fmt;
use std::path::Path;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use serde::{Deserialize, Serialize};
use troupe_protocol::ws::AccountEnrollmentGrantClaims;

use crate::web::host_policy::RemotePolicy;

use super::challenge::{valid_spki, verify_signature, Error as ChallengeError};
use super::devices::approval_code_hash;
use super::identity::HostIdentity;
use super::pairing::{validate_device_field, Error as PairingError, MAX_PENDING_DEVICES};
use super::persistence;
use super::principal::RemoteAuth;
use super::registry::{Access, Approval, Credential, Device, DeviceOrigin, DeviceRegistry};

pub const DEFAULT_CONNECT_URL: &str = "https://connect.usetroupe.dev";
pub(crate) const CONNECT_CONFIG_FILE: &str = "connect.json";
pub(crate) const PENDING_REQUEST_FILE: &str = "connect_pending_request.json";
const GRANT_CLOCK_SKEW_MS: u64 = 60_000;

pub fn validate_connect_url(raw: &str) -> Result<String, (String, String)> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| {
        (
            "INVALID_CONNECT_URL".to_string(),
            "Invalid Troupe Connect server URL.".to_string(),
        )
    })?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err((
            "INVALID_CONNECT_URL".to_string(),
            "Troupe Connect server URL cannot include credentials or query parameters.".to_string(),
        ));
    }
    let host = parsed.host_str().unwrap_or_default();
    let is_loopback = host == "127.0.0.1" || host == "localhost" || host == "[::1]";
    match parsed.scheme() {
        "https" => Ok(parsed.origin().ascii_serialization()),
        "http" if is_loopback => Ok(parsed.origin().ascii_serialization()),
        _ => Err((
            "INVALID_CONNECT_URL".to_string(),
            "Troupe Connect requires an HTTPS URL (or localhost for local development)."
                .to_string(),
        )),
    }
}

/// The hosted web app of each Troupe Connect deployment, by relay origin.
const HOSTED_APPS: [(&str, &str); 2] = [
    ("https://connect.usetroupe.dev", "https://app.usetroupe.dev"),
    ("https://connect-dev.usetroupe.dev", "https://app-dev.usetroupe.dev"),
];

/// Whether `origin` (canonical form) is a hosted web app, which Troupe serves
/// itself and which reaches a host only through the relay.
pub(crate) fn is_hosted_app_origin(origin: &str) -> bool {
    HOSTED_APPS.iter().any(|(_, app)| *app == origin)
}

pub(crate) fn allowed_app_origins_for_config(cfg: &ConnectConfigFile) -> Vec<String> {
    if !cfg.linked {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(app_url) = cfg.app_public_url.as_deref() {
        if let Ok(canon) = validate_connect_url(app_url) {
            out.push(canon);
        }
    }
    if let Ok(connect_origin) = validate_connect_url(&cfg.connect_url) {
        let default_app = HOSTED_APPS.iter().find(|(connect, _)| *connect == connect_origin);
        if let Some((_, app)) = default_app {
            if !out.iter().any(|o| o == app) {
                out.push(app.to_string());
            }
        }
    }
    out
}

pub fn sign_host_transcript(host: &HostIdentity, transcript: &str) -> Result<String, String> {
    let pkcs8 = B64
        .decode(host.private_pkcs8.as_bytes())
        .map_err(|_| "corrupt host private key".to_string())?;
    let rng = SystemRandom::new();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8, &rng)
        .map_err(|_| "cannot load host P-256 key".to_string())?;
    let sig = pair
        .sign(&rng, transcript.as_bytes())
        .map_err(|_| "host P-256 signature failed".to_string())?;
    Ok(B64.encode(sig.as_ref()))
}

pub fn sign_host_link_attestation(
    host: &HostIdentity,
    github_user_id: u64,
    timestamp_ms: u64,
) -> Result<String, String> {
    let transcript =
        format!("troupe-connect-host-v1\n{}\n{github_user_id}\n{timestamp_ms}", host.id);
    sign_host_transcript(host, &transcript)
}

pub fn sign_relay_host_auth(host: &HostIdentity, timestamp_ms: u64) -> Result<String, String> {
    let transcript = format!("troupe-connect-relay-host-v1\n{}\n{timestamp_ms}", host.id);
    sign_host_transcript(host, &transcript)
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRemoteUnlink {
    pub connect_url: String,
    pub host_id: String,
    pub host_link_token: String,
}

impl fmt::Debug for PendingRemoteUnlink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingRemoteUnlink")
            .field("connect_url", &self.connect_url)
            .field("host_id", &self.host_id)
            .field("host_link_token", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectConfigFile {
    pub version: u32,
    pub linked: bool,
    pub connect_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_public_url: Option<String>,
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
    /// Whether usage telemetry has recorded who owns the current link. False
    /// for links made before the event existed, so those are recorded too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_link_reported: bool,
    /// The current link was made by a process without telemetry, such as
    /// `troupe-server connect`, so the server still has to count it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link_uncounted: bool,
    /// Remote revocations still owed to a control plane, kept apart from the
    /// active link so linking elsewhere cannot drop them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_unlinks: Vec<PendingRemoteUnlink>,
}

impl fmt::Debug for ConnectConfigFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectConfigFile")
            .field("linked", &self.linked)
            .field("connect_url", &self.connect_url)
            .field("app_public_url", &self.app_public_url)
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
            .field("pending_unlinks", &self.pending_unlinks)
            .finish()
    }
}

pub fn default_workspace_root() -> String {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok();
    default_workspace_root_from(home.as_deref(), &std::env::temp_dir())
}

/// The home-based default when it passes workspace validation, else the
/// temp-dir fallback.
pub(crate) fn default_workspace_root_from(home: Option<&str>, temp_dir: &Path) -> String {
    let passes = |candidate: &Path| {
        resolve_workspace_root_canonical(&candidate.to_string_lossy(), Path::new("")).is_ok()
    };
    home.map(|s| std::path::PathBuf::from(s.trim()))
        .filter(|p| p.is_absolute())
        .map(|p| p.join("TroupeProjects"))
        .filter(|candidate| passes(candidate))
        .unwrap_or_else(|| temp_dir.join("troupe-user").join("TroupeProjects"))
        .to_string_lossy()
        .into_owned()
}

fn require_directory(path: std::path::PathBuf) -> Result<std::path::PathBuf, (String, String)> {
    if path.is_dir() {
        Ok(path)
    } else {
        Err((
            "INVALID_WORKSPACE_ROOT".to_string(),
            format!("'{}' exists but is not a directory.", path.display()),
        ))
    }
}

fn canonicalize_allowing_missing_tail(path: &Path) -> Result<std::path::PathBuf, (String, String)> {
    use std::path::Component;
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err((
            "INVALID_WORKSPACE_ROOT".to_string(),
            "Workspace root must be an absolute path without '..' segments.".to_string(),
        ));
    }
    let clean: std::path::PathBuf = path
        .components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect();
    if clean.exists() {
        return clean
            .canonicalize()
            .map_err(|e| {
                (
                    "INVALID_WORKSPACE_ROOT".to_string(),
                    format!("Cannot resolve workspace root '{}': {e}", clean.display()),
                )
            })
            .and_then(require_directory);
    }
    let mut ancestor = clean.clone();
    let mut tail_parts = Vec::new();
    loop {
        if ancestor.exists() {
            let mut base = require_directory(ancestor.canonicalize().map_err(|e| {
                (
                    "INVALID_WORKSPACE_ROOT".to_string(),
                    format!("Cannot resolve workspace parent '{}': {e}", ancestor.display()),
                )
            })?)?;
            for part in tail_parts.into_iter().rev() {
                base.push(part);
            }
            return Ok(base);
        }
        let Some(name) = ancestor.file_name().map(|n| n.to_os_string()) else {
            return Err((
                "INVALID_WORKSPACE_ROOT".to_string(),
                "Workspace root has no existing parent directory.".to_string(),
            ));
        };
        tail_parts.push(name);
        let Some(parent) = ancestor.parent() else {
            return Err((
                "INVALID_WORKSPACE_ROOT".to_string(),
                "Workspace root has no existing parent directory.".to_string(),
            ));
        };
        ancestor = parent.to_path_buf();
    }
}

pub fn resolve_workspace_root_canonical(
    raw: &str,
    state_dir: &Path,
) -> Result<std::path::PathBuf, (String, String)> {
    use std::path::Component;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err((
            "INVALID_WORKSPACE_ROOT".to_string(),
            "Workspace root cannot be empty.".to_string(),
        ));
    }
    let resolved = canonicalize_allowing_missing_tail(Path::new(trimmed))?;
    let normal_parts: Vec<String> = resolved
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if normal_parts.len() < 2 {
        return Err((
            "INVALID_WORKSPACE_ROOT".to_string(),
            "Workspace root must be a dedicated subdirectory, not a filesystem or top-level OS root."
                .to_string(),
        ));
    }
    let first = normal_parts[0].to_ascii_lowercase();
    let second = normal_parts.get(1).map(|s| s.to_ascii_lowercase());
    let is_forbidden_system = matches!(
        first.as_str(),
        "etc"
            | "usr"
            | "bin"
            | "sbin"
            | "lib"
            | "lib64"
            | "opt"
            | "proc"
            | "sys"
            | "dev"
            | "boot"
            | "root"
            | "system"
            | "library"
            | "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
    ) || (first == "var"
        && !(second.as_deref() == Some("folders") && normal_parts.len() >= 4))
        || (first == "private"
            && match second.as_deref() {
                Some("etc") => true,
                Some("var") => {
                    !(normal_parts.get(2).map(|s| s.as_str()) == Some("folders")
                        && normal_parts.len() >= 5)
                }
                Some("tmp") => normal_parts.len() < 3,
                _ => false,
            })
        || (matches!(first.as_str(), "home" | "users") && normal_parts.len() < 3);
    if is_forbidden_system {
        return Err((
            "INVALID_WORKSPACE_ROOT".to_string(),
            "Workspace root cannot point to an operating system or top-level user directory."
                .to_string(),
        ));
    }

    for var in ["HOME", "USERPROFILE"] {
        if let Ok(home_raw) = std::env::var(var) {
            let home_trimmed = home_raw.trim();
            if !home_trimmed.is_empty() {
                if let Ok(home_canon) = canonicalize_allowing_missing_tail(Path::new(home_trimmed))
                {
                    if resolved == home_canon {
                        return Err((
                            "INVALID_WORKSPACE_ROOT".to_string(),
                            "Workspace root must be a dedicated subfolder, not your entire home directory."
                                .to_string(),
                        ));
                    }
                    if let Ok(rel) = resolved.strip_prefix(&home_canon) {
                        if rel
                            .components()
                            .next()
                            .is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                        {
                            return Err((
                                "INVALID_WORKSPACE_ROOT".to_string(),
                                "Workspace root cannot be inside a hidden dot-directory under your home folder."
                                    .to_string(),
                            ));
                        }
                    }
                }
            }
        }
    }

    if !state_dir.as_os_str().is_empty() {
        let state_canon = resolve_state_dir(state_dir)?;
        if resolved.starts_with(&state_canon) || state_canon.starts_with(&resolved) {
            return Err((
                "INVALID_WORKSPACE_ROOT".to_string(),
                "Workspace root cannot overlap the Troupe state directory.".to_string(),
            ));
        }
    }

    if crate::web::host_secrets::snapshot().exposes(&resolved) {
        return Err((
            "INVALID_WORKSPACE_ROOT".to_string(),
            "Workspace root cannot overlap protected host credentials.".to_string(),
        ));
    }

    Ok(resolved)
}

/// Resolve `path` the way the filesystem does: the longest existing prefix
/// is canonicalized (so `link/..` follows the symlink first), and only the
/// missing tail is normalized lexically.
fn resolve_state_dir(path: &Path) -> Result<std::path::PathBuf, (String, String)> {
    use std::path::Component;
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|_| {
                (
                    "INVALID_WORKSPACE_ROOT".to_string(),
                    "Failed to resolve host working directory.".to_string(),
                )
            })?
            .join(path)
    };
    let components: Vec<Component<'_>> = abs.components().collect();
    let (mut out, rest) = (1..=components.len())
        .rev()
        .find_map(|split| {
            let prefix: std::path::PathBuf = components[..split].iter().collect();
            prefix.canonicalize().ok().map(|canon| (canon, &components[split..]))
        })
        .unwrap_or_else(|| (std::path::PathBuf::new(), &components[..]));
    for comp in rest {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    Ok(out)
}

pub fn validate_workspace_root(raw: &str, state_dir: &Path) -> Result<String, (String, String)> {
    let resolved = resolve_workspace_root_canonical(raw, state_dir)?;
    Ok(crate::web::fs_api::without_verbatim_prefix(
        &resolved.to_string_lossy(),
    ))
}

impl Default for ConnectConfigFile {
    fn default() -> Self {
        Self {
            version: 1,
            linked: false,
            connect_url: std::env::var("TROUPE_CONNECT_URL")
                .unwrap_or_else(|_| DEFAULT_CONNECT_URL.to_string()),
            app_public_url: None,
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
            owner_link_reported: false,
            link_uncounted: false,
            pending_unlinks: Vec::new(),
        }
    }
}

pub(crate) fn acquire_connect_file_lock(dir: &Path) -> persistence::Result<std::fs::File> {
    if let Err(e) = std::fs::symlink_metadata(dir) {
        if e.kind() == std::io::ErrorKind::NotFound {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(dir)?;
            }
            #[cfg(not(unix))]
            {
                std::fs::create_dir_all(dir)?;
            }
        }
    }
    let remote_dir = persistence::remote(dir)?;
    let lock_path = remote_dir.join("connect.lock");
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = opts.open(&lock_path)?;
    file.lock()?;
    Ok(file)
}

impl ConnectConfigFile {
    pub fn load(dir: &Path) -> persistence::Result<Option<Self>> {
        let remote_dir = match persistence::remote_existing(dir) {
            Ok(d) => d,
            Err(persistence::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(err) => return Err(err),
        };
        let path = remote_dir.join(CONNECT_CONFIG_FILE);
        match persistence::read::<Self>(&path) {
            Ok(mut cfg) => {
                if cfg.workspace_root.trim().is_empty() {
                    cfg.workspace_root = default_workspace_root();
                }
                if cfg.connect_url.trim().is_empty() {
                    cfg.connect_url = DEFAULT_CONNECT_URL.to_string();
                }
                Ok(Some(cfg))
            }
            Err(persistence::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn load_or_default(dir: &Path) -> Self {
        Self::load(dir).ok().flatten().unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> persistence::Result<()> {
        write_reconciled(&persistence::remote(dir)?.join(CONNECT_CONFIG_FILE), self)
    }

    pub fn has_pending_unlink(&self) -> bool {
        !self.pending_unlinks.is_empty()
    }
}

/// `persistence::write` can fail after its rename already made the new file
/// visible (the parent directory sync is fallible). Like the device registry
/// and QR pairing, read the file back: when it holds exactly `value` the write
/// committed, so callers run their follow-up actions; otherwise the original
/// error stands.
fn write_reconciled<T: Serialize>(path: &Path, value: &T) -> persistence::Result<()> {
    let Err(err) = persistence::write(path, value, false) else {
        return Ok(());
    };
    let intended = serde_json::to_value(value).ok();
    let visible = persistence::read::<serde_json::Value>(path).ok();
    if intended.is_some() && visible == intended {
        log::warn!("Troupe Connect state replaced, but its directory sync failed: {err:?}");
        return Ok(());
    }
    Err(err)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingHeadlessRequest {
    pub version: u32,
    pub connect_url: String,
    pub request_id: String,
    pub code: String,
    /// The only account that may approve; `None` lets any signed-in account open the link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_github_login: Option<String>,
    /// The one-click `.../link?code=` URL. It is a bearer secret until the request ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub expires_at_ms: u64,
}

impl PendingHeadlessRequest {
    pub fn load(dir: &Path) -> Option<Self> {
        let remote_dir = persistence::remote_existing(dir).ok()?;
        persistence::read::<Self>(&remote_dir.join(PENDING_REQUEST_FILE)).ok()
    }

    pub fn save(&self, dir: &Path) -> persistence::Result<()> {
        write_reconciled(&persistence::remote(dir)?.join(PENDING_REQUEST_FILE), self)
    }

    /// Delete the pending ticket. An already absent ticket counts as removed;
    /// any other failure is returned so callers do not report a cancellation
    /// that did not happen.
    pub fn remove(dir: &Path) -> persistence::Result<()> {
        let remote_dir = match persistence::remote_existing(dir) {
            Ok(d) => d,
            Err(persistence::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(());
            }
            Err(err) => return Err(err),
        };
        match std::fs::remove_file(remote_dir.join(PENDING_REQUEST_FILE)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// Best-effort [`Self::remove`] for cleanup paths that cannot act on a failure.
    pub fn clear(dir: &Path) {
        if let Err(err) = Self::remove(dir) {
            log::warn!("Cannot remove the pending Troupe Connect link request: {err:?}");
        }
    }
}

const CONNECT_RETRY_TTL_MS: u64 = 30_000;

#[derive(Clone)]
struct CachedConnectEnrollment {
    device_id: String,
    credential: String,
    credential_hash: String,
    approval_code: Option<String>,
    approval_code_hash: Option<String>,
    issued_at_ms: u64,
}

fn connect_retry_cache() -> &'static parking_lot::Mutex<
    std::collections::HashMap<(std::path::PathBuf, String), CachedConnectEnrollment>,
> {
    static CACHE: std::sync::OnceLock<
        parking_lot::Mutex<
            std::collections::HashMap<(std::path::PathBuf, String), CachedConnectEnrollment>,
        >,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(parking_lot::Mutex::default)
}

pub(crate) struct ConnectEnrollment {
    pub(crate) device: Device,
    pub(crate) credential: String,
    pub(crate) approval_code: Option<String>,
    pub(crate) created: bool,
    /// A new approval code was issued (this computer should hear about it).
    /// `false` when a retry or an open request hands back its current code.
    pub(crate) fresh_code: bool,
    /// An existing account device left view-only for full access
    /// ([`super::device_approval::upgrades_to_full_access`]).
    pub(crate) upgraded: bool,
}

/// Save `next` and adopt it. On a reported write error, re-read the registry:
/// when it holds exactly `next` the rename landed and the credential is
/// delivered; otherwise memory follows the disk and the error stands.
fn commit_registry(
    dir: &Path,
    registry: &mut DeviceRegistry,
    next: DeviceRegistry,
) -> Result<(), PairingError> {
    if next.save(dir).is_ok() {
        *registry = next;
        return Ok(());
    }
    let Ok(persisted) = DeviceRegistry::load(dir) else {
        return Err(PairingError::Unavailable);
    };
    let intended = serde_json::to_value(&next).ok();
    let committed = intended.is_some() && serde_json::to_value(&persisted).ok() == intended;
    *registry = persisted;
    if committed {
        log::warn!("Troupe Connect enrollment committed, but its directory sync failed");
        Ok(())
    } else {
        Err(PairingError::Unavailable)
    }
}

pub(crate) fn random_approval_code() -> Result<String, PairingError> {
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

        let dir_key = super::principal::normalized_state_dir(&self.storage_dir);
        let cache_key = (dir_key.clone(), public_spki.to_string());
        let mut registry = self.registry.write();
        let mut cache = connect_retry_cache().lock();
        cache.retain(|k, v| {
            k.0 != dir_key || now.saturating_sub(v.issued_at_ms) <= CONNECT_RETRY_TTL_MS
        });

        if registry.is_forgotten_key(public_spki) {
            return Err(PairingError::Revoked);
        }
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
            let existing_row = &registry.devices[index];
            let upgrade =
                super::device_approval::upgrades_to_full_access(&registry, existing_row, &access);
            if let Some(cached) = cache.get(&cache_key).cloned().filter(|_| !upgrade) {
                let fresh = now >= cached.issued_at_ms
                    && now.saturating_sub(cached.issued_at_ms) <= CONNECT_RETRY_TTL_MS;
                let cred_matches = cached.device_id == existing_row.id
                    && cached.credential_hash == existing_row.credential_hash;
                // A pending enrollment and an open request to make changes
                // both carry a code the retry must replay unchanged.
                let open_code = existing_row.awaits_owner();
                let code_matches = if open_code {
                    cached.approval_code.is_some()
                        && existing_row.approval_code_hash == cached.approval_code_hash
                } else {
                    matches!(existing_row.approval, Approval::Approved)
                };
                if fresh && cred_matches && code_matches {
                    let approval_code = if open_code {
                        cached.approval_code
                    } else {
                        None
                    };
                    return Ok(ConnectEnrollment {
                        device: existing_row.clone(),
                        credential: cached.credential,
                        approval_code,
                        created: false,
                        fresh_code: false,
                        upgraded: false,
                    });
                }
            }
            let credential = Credential::generate().map_err(|_| PairingError::Unavailable)?;
            let cred_hash = credential.hash();
            let mut next = registry.clone();
            let existing = &mut next.devices[index];
            existing.last_seen = now;
            existing.credential_hash = cred_hash.clone();
            if upgrade {
                existing.access = Access::FullControl;
                existing.approval_code_hash = None;
                let id = existing.id.clone();
                next.ceiling_capped_devices.retain(|known| known != &id);
            }
            // An open request to make changes keeps the code the owner may be
            // comparing (see `change_requests`); a pending enrollment, or a
            // request whose code this host no longer holds, gets a new one.
            let kept = if existing.changes_requested() {
                self.change_requests.lock().reusable_code(
                    &existing.id,
                    existing.approval_code_hash.as_deref(),
                    now,
                )
            } else {
                None
            };
            let fresh_code = kept.is_none() && existing.awaits_owner();
            let approval_code = if let Some(code) = kept {
                Some(code)
            } else if existing.awaits_owner() {
                let code = random_approval_code()?;
                existing.approval_code_hash = Some(approval_code_hash(&code));
                Some(code)
            } else {
                None
            };
            let updated = existing.clone();
            commit_registry(&self.storage_dir, &mut registry, next)?;
            // Remember the code only once it is on disk, so a failed commit
            // never leaves a memo for a hash the registry does not hold.
            if let (true, true, Some(code)) =
                (fresh_code, updated.changes_requested(), approval_code.as_deref())
            {
                self.change_requests.lock().record_issued(&updated.id, code, now);
            }
            if upgrade {
                log::info!(
                    "Troupe Connect device {} given full access on sign-in: approval is not required",
                    crate::web::ws::ClientIdentity::log_label(&updated.id)
                );
            }
            let cred_plain = credential.expose().to_string();
            cache.insert(
                cache_key,
                CachedConnectEnrollment {
                    device_id: updated.id.clone(),
                    credential: cred_plain.clone(),
                    credential_hash: cred_hash,
                    approval_code: approval_code.clone(),
                    approval_code_hash: updated.approval_code_hash.clone(),
                    issued_at_ms: now,
                },
            );
            return Ok(ConnectEnrollment {
                device: updated,
                credential: cred_plain,
                approval_code,
                created: false,
                fresh_code,
                upgraded: upgrade,
            });
        }

        let waiting = registry.devices.iter().filter(|d| d.awaits_owner()).count();
        if registry.require_approval && waiting >= MAX_PENDING_DEVICES {
            return Err(PairingError::PendingLimit);
        }
        let credential = Credential::generate().map_err(|_| PairingError::Unavailable)?;
        let cred_hash = credential.hash();
        // A host that requires approval keeps the pending flow. Otherwise the
        // device has proven the linked owner's account and gets the ceiling at
        // once: full control when remote writes and the policy allow it.
        let (approval, access, approval_code, code_hash) = if registry.require_approval {
            let code = random_approval_code()?;
            let hash = approval_code_hash(&code);
            (Approval::Pending, access, Some(code), Some(hash))
        } else {
            (Approval::Approved, access, None, None)
        };
        // The setting belongs to one key. Without this, signing in again from
        // a new browser profile would get approving back.
        let can_approve = connect_approving_turned_off(&registry).then_some(false);
        let device = Device {
            id: uuid::Uuid::new_v4().to_string(),
            name: device_name,
            platform: device_platform,
            first_seen: now,
            last_seen: now,
            can_approve,
            access,
            approval,
            public_spki: public_spki.to_string(),
            credential_hash: cred_hash.clone(),
            revoked: false,
            approval_code_hash: code_hash.clone(),
            origin: DeviceOrigin::Connect,
            legacy_device_id: None,
        };
        let mut next = registry.clone();
        next.devices.push(device.clone());
        if !registry.require_approval && matches!(device.access, Access::ViewOnly) {
            next.ceiling_capped_devices.push(device.id.clone());
        }
        commit_registry(&self.storage_dir, &mut registry, next)?;
        if let (true, Some(code)) = (device.changes_requested(), approval_code.as_deref()) {
            self.change_requests.lock().record_issued(&device.id, code, now);
        }
        let cred_plain = credential.expose().to_string();
        cache.insert(
            cache_key,
            CachedConnectEnrollment {
                device_id: device.id.clone(),
                credential: cred_plain.clone(),
                credential_hash: cred_hash,
                approval_code: approval_code.clone(),
                approval_code_hash: code_hash,
                issued_at_ms: now,
            },
        );
        log::info!(
            "Troupe Connect account device {} enrolled (approval={:?}, access={:?}, requireApproval={}, approvingWithheld={})",
            crate::web::ws::ClientIdentity::log_label(&device.id),
            device.approval,
            device.access,
            registry.require_approval,
            can_approve.is_some()
        );
        let fresh_code = approval_code.is_some();
        Ok(ConnectEnrollment {
            device,
            credential: cred_plain,
            approval_code,
            created: true,
            fresh_code,
            upgraded: false,
        })
    }
}

/// Whether approving is explicitly off on any Troupe Connect device. Every one
/// of them proves the same owner account, so a new sign-in cannot be told apart
/// from the device that was turned off. Removed devices count too, or a device
/// could remove itself and sign in again.
fn connect_approving_turned_off(registry: &DeviceRegistry) -> bool {
    registry
        .devices
        .iter()
        .any(|device| device.origin == DeviceOrigin::Connect && device.can_approve == Some(false))
}

#[cfg(test)]
#[path = "connect_grant_tests.rs"]
mod tests;
