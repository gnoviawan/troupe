//! Administrator host policy for remote access.
//!
//! The policy is process-wide input read once at startup. It is deliberately
//! not part of the user's settings: the environment variable wins when present,
//! otherwise the platform policy file is read. Invalid or unreadable policy
//! input fails closed to [`RemotePolicy::Off`].

use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Serialize;

/// The message remote-access controls and API errors show when the policy is `off`.
pub const ADMIN_OFF_MESSAGE: &str = "Turned off by your administrator";
/// The message remote-access controls show when the policy is `view-only`.
pub const ADMIN_VIEW_ONLY_MESSAGE: &str = "Limited to view-only by your administrator";
/// The stable machine code carried by IPC/WS/API refusals caused by `off`.
pub const REMOTE_POLICY_OFF_CODE: &str = "REMOTE_POLICY_OFF";

/// How much remote access the administrator permits on this host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RemotePolicy {
    /// No administrator restriction.
    Unrestricted,
    /// Remote clients may view but never mutate host state.
    ViewOnly,
    /// Remote access is disabled outright.
    Off,
}

impl RemotePolicy {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unrestricted => "unrestricted",
            Self::ViewOnly => "view-only",
            Self::Off => "off",
        }
    }

    #[must_use]
    pub const fn is_off(self) -> bool {
        matches!(self, Self::Off)
    }

    #[must_use]
    pub const fn forces_view_only(self) -> bool {
        matches!(self, Self::ViewOnly | Self::Off)
    }
}

/// Typed refusal returned when a remote listener or tunnel is started under `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemotePolicyError;

impl std::fmt::Display for RemotePolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(ADMIN_OFF_MESSAGE)
    }
}

impl std::error::Error for RemotePolicyError {}

/// Refuse to start remote access when the policy is `off`.
pub fn ensure_remote_start_allowed(policy: RemotePolicy) -> Result<(), RemotePolicyError> {
    if policy.is_off() {
        Err(RemotePolicyError)
    } else {
        Ok(())
    }
}

/// Refuse a non-loopback primary or setup bind when the policy is `off`.
/// Loopback stays available because `off` disables remote access, not local use.
pub fn ensure_bind_allowed(
    policy: RemotePolicy,
    non_loopback: bool,
) -> Result<(), RemotePolicyError> {
    if non_loopback {
        ensure_remote_start_allowed(policy)
    } else {
        Ok(())
    }
}

/// Policy value after the env boundary's fail-closed rule.
#[cfg(test)]
pub(crate) fn env_value_or_off(raw: &str) -> RemotePolicy {
    parse_policy_value(raw).unwrap_or(RemotePolicy::Off)
}

/// Policy value after the file boundary's fail-closed rule.
#[cfg(test)]
pub(crate) fn file_contents_or_off(contents: &str) -> RemotePolicy {
    parse_policy_toml(contents).unwrap_or(RemotePolicy::Off)
}

/// Whether an origin may complete bearer-token authentication. A directly
/// connected loopback peer is the local desktop/server use case and is never
/// remote access for this policy; a proxied loopback peer is remote until
/// proven otherwise because the proxy hides the real origin.
#[must_use]
pub fn token_auth_allowed_for_origin(
    peer: std::net::SocketAddr,
    proxied: bool,
    policy: RemotePolicy,
) -> bool {
    (peer.ip().is_loopback() && !proxied) || !policy.is_off()
}

/// Whether a directly connected peer may complete bearer-token authentication.
#[must_use]
pub fn token_auth_allowed_for_peer(peer: std::net::SocketAddr, policy: RemotePolicy) -> bool {
    token_auth_allowed_for_origin(peer, false, policy)
}

/// Whether the current host policy allows token authentication for an origin.
#[must_use]
pub fn token_auth_allowed(peer: std::net::SocketAddr, proxied: bool) -> bool {
    token_auth_allowed_for_origin(peer, proxied, current())
}

/// The process-wide policy. The first read is cached for the process lifetime;
/// entrypoints call [`load_at_startup`] before serving so later administrator
/// edits do not change a running host.
#[must_use]
pub fn current() -> RemotePolicy {
    load_at_startup()
}

/// Read and pin the process-wide policy. Repeated calls return the pinned value.
pub fn load_at_startup() -> RemotePolicy {
    static POLICY: OnceLock<RemotePolicy> = OnceLock::new();
    *POLICY.get_or_init(read_policy)
}

fn read_policy() -> RemotePolicy {
    match std::env::var("TROUPE_REMOTE_POLICY") {
        Ok(value) => match parse_policy_value(&value) {
            Ok(policy) => {
                tracing::info!(
                    target: "termul::web::host_policy",
                    policy = policy.as_str(),
                    "administrator remote-access policy loaded from TROUPE_REMOTE_POLICY"
                );
                policy
            }
            Err(reason) => {
                tracing::warn!(
                    target: "termul::web::host_policy",
                    reason = %reason,
                    "invalid TROUPE_REMOTE_POLICY; failing closed"
                );
                RemotePolicy::Off
            }
        },
        Err(std::env::VarError::NotUnicode(_)) => {
            tracing::warn!(
                target: "termul::web::host_policy",
                "TROUPE_REMOTE_POLICY is not unicode; failing closed"
            );
            RemotePolicy::Off
        }
        Err(std::env::VarError::NotPresent) => {
            let path = policy_file_path();
            match read_policy_file(&path) {
                PolicyFile::Absent => RemotePolicy::Unrestricted,
                PolicyFile::Parsed(policy) => {
                    tracing::info!(
                        target: "termul::web::host_policy",
                        policy = policy.as_str(),
                        path = %path.display(),
                        "administrator remote-access policy loaded"
                    );
                    policy
                }
                PolicyFile::Invalid(reason) => {
                    tracing::warn!(
                        target: "termul::web::host_policy",
                        path = %path.display(),
                        reason = %reason,
                        "administrator remote-access policy is unreadable or invalid; failing closed"
                    );
                    RemotePolicy::Off
                }
            }
        }
    }
}

/// Platform policy-file location.
#[must_use]
pub fn policy_file_path() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        PathBuf::from("/etc/troupe/policy.toml")
    }
    #[cfg(target_os = "macos")]
    {
        PathBuf::from("/Library/Application Support/Troupe/policy.toml")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
            .join("Troupe")
            .join("policy.toml")
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        PathBuf::from("/etc/troupe/policy.toml")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PolicyFile {
    Absent,
    Parsed(RemotePolicy),
    Invalid(String),
}

pub(crate) fn read_policy_file(path: &std::path::Path) -> PolicyFile {
    match std::fs::read_to_string(path) {
        Ok(contents) => match parse_policy_toml(&contents) {
            Ok(policy) => PolicyFile::Parsed(policy),
            Err(reason) => PolicyFile::Invalid(reason),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PolicyFile::Absent,
        Err(error) => PolicyFile::Invalid(error.to_string()),
    }
}

/// Parse the narrow policy document shape. The file is deliberately strict:
/// blank lines and comments are accepted, every setting line must be a valid
/// `remote = "..."` assignment, and a file without exactly one `remote` key
/// is invalid.
pub(crate) fn parse_policy_toml(contents: &str) -> Result<RemotePolicy, String> {
    let mut remote = None;
    for (index, raw_line) in contents.lines().enumerate() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {} is not a key/value assignment", index + 1))?;
        if key.trim() != "remote" {
            return Err(format!("line {} sets unknown policy key", index + 1));
        }
        if remote.is_some() {
            return Err("remote policy key is duplicated".to_string());
        }
        let value = parse_toml_string(value.trim())
            .ok_or_else(|| format!("line {} does not quote the remote policy value", index + 1))?;
        remote = Some(
            parse_policy_value(&value).map_err(|reason| format!("line {}: {reason}", index + 1))?,
        );
    }
    remote.ok_or_else(|| "remote policy key is missing".to_string())
}

pub(crate) fn parse_policy_value(raw: &str) -> Result<RemotePolicy, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "allow" => Ok(RemotePolicy::Unrestricted),
        "view-only" => Ok(RemotePolicy::ViewOnly),
        "off" => Ok(RemotePolicy::Off),
        _ => Err(format!("unknown remote policy value `{}`", raw.trim())),
    }
}

fn parse_toml_string(raw: &str) -> Option<String> {
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        let inner = &raw[1..raw.len() - 1];
        if inner.chars().any(|c| c == '\\' || c == '"' || c.is_control()) {
            return None;
        }
        return Some(inner.to_string());
    }
    if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        let inner = &raw[1..raw.len() - 1];
        if inner.chars().any(|c| c == '\'' || c.is_control()) {
            return None;
        }
        return Some(inner.to_string());
    }
    None
}

fn strip_toml_comment(line: &str) -> &str {
    let mut quote = None;
    for (index, ch) in line.char_indices() {
        match (quote, ch) {
            (None, '"' | '\'') => quote = Some(ch),
            (Some(active), c) if c == active => quote = None,
            (None, '#') => return &line[..index],
            _ => {}
        }
    }
    line
}

#[cfg(test)]
#[path = "host_policy_tests.rs"]
mod tests;
