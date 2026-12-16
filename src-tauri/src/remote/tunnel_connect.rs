//! The Troupe Connect address choice: whether a linked host may use its
//! Connect-managed tunnel, and the switch that makes `TunnelMode::load`
//! follow Connect again after a saved override.
use super::{connect_managed_tunnel, routes_path, ConfigResult, TunnelConfigError, TunnelMode};
use serde::Serialize;
use std::path::Path;

pub const E2EE_ONLY_NO_PUBLIC_ADDRESS: &str =
    "The web address is off while End-to-end encrypted only is on.";

/// Whether End-to-end encrypted only forbids any public web address (Quick,
/// named, managed or external). Follows the saved switch alone, as the
/// Settings page does; an unreadable Connect config fails closed.
pub fn public_address_blocked(state: &Path) -> bool {
    match crate::web::auth::connect_grant::ConnectConfigFile::load(state) {
        Ok(cfg) => cfg.is_some_and(|cfg| cfg.e2ee_only),
        Err(_) => true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectTunnelUnavailable {
    NotLinked,
    E2eeOnly,
    NotProvisioned,
}

impl ConnectTunnelUnavailable {
    pub fn message(self) -> &'static str {
        match self {
            Self::NotLinked => "Link this host to Troupe Connect to use its stable address.",
            Self::E2eeOnly => {
                "The Troupe Connect address is off while end-to-end encrypted relay only is on."
            }
            Self::NotProvisioned => "Troupe Connect has not assigned this host an address yet.",
        }
    }
}

/// Non-secret view of the Connect-managed tunnel for the Settings choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectTunnelChoice {
    pub available: bool,
    pub hostname: Option<String>,
    pub unavailable_reason: Option<ConnectTunnelUnavailable>,
}

impl ConnectTunnelChoice {
    pub fn load(state: &Path) -> Self {
        let cfg = crate::web::auth::connect_grant::ConnectConfigFile::load(state)
            .ok()
            .flatten();
        let blocked = match cfg {
            Some(cfg) if cfg.linked && cfg.e2ee_only => Some(ConnectTunnelUnavailable::E2eeOnly),
            Some(cfg) if cfg.linked => None,
            _ => Some(ConnectTunnelUnavailable::NotLinked),
        };
        let managed = match blocked {
            Some(_) => None,
            None => connect_managed_tunnel(state),
        };
        match managed {
            Some(TunnelMode::Managed { hostname, .. }) => Self {
                available: true,
                hostname: Some(hostname),
                unavailable_reason: None,
            },
            _ => Self {
                available: false,
                hostname: None,
                unavailable_reason: Some(
                    blocked.unwrap_or(ConnectTunnelUnavailable::NotProvisioned),
                ),
            },
        }
    }
}

impl TunnelMode {
    /// Switch to the Connect-managed tunnel: resolve it from the current
    /// Connect config and drop any saved override, so later loads follow
    /// Connect (and fall back to Quick after an unlink or E2EE-only switch).
    pub fn use_connect(state: &Path) -> ConfigResult<Self> {
        let Some(mode) = connect_managed_tunnel(state) else {
            let reason = ConnectTunnelChoice::load(state)
                .unavailable_reason
                .unwrap_or(ConnectTunnelUnavailable::NotProvisioned);
            return Err(TunnelConfigError::Invalid {
                reason: reason.message().into(),
            });
        };
        clear_saved(state)?;
        Ok(mode)
    }
}

#[cfg(unix)]
fn clear_saved(state: &Path) -> ConfigResult<()> {
    use rustix::fs::{unlinkat, AtFlags};
    use rustix::io::Errno;
    use std::os::fd::AsFd as _;

    let Some(dir) = super::secure_remote_dir(state, false)? else {
        return Ok(());
    };
    match unlinkat(dir.as_fd(), "routes.json", AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(error) => Err(TunnelConfigError::Io {
            operation: "remove",
            path: routes_path(state),
            message: error.to_string(),
        }),
    }
}

#[cfg(not(unix))]
fn clear_saved(state: &Path) -> ConfigResult<()> {
    let path = routes_path(state);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(TunnelConfigError::Io {
            operation: "remove",
            path,
            message: error.to_string(),
        }),
    }
}
