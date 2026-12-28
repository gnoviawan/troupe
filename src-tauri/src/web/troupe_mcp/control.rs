//! Settings → Troupe MCP on this host: what the page shows and the changes it
//! makes. The Tauri commands and the `/host/troupe-mcp` routes both call
//! here, so the desktop and a browser see the same state.
//!
//! Turning Troupe MCP off takes effect on the next request: the `/mcp` gate
//! refuses it, so an open MCP session can make no further call. On a desktop
//! host the local listener also stops and its discovery file is removed.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::clients::{self, ActivityEntry, ConnectedClient};
use super::local;
use super::settings::{self, McpSettings};
use super::{shim, MCP_PATH};

pub use super::settings::{MAX_PORT, MIN_PORT};

/// The desktop's own listener, as the settings page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalStatus {
    /// Where it listens now; `None` while off or when it could not start.
    pub port: Option<u16>,
    /// The saved port was taken, so it listens on a fallback.
    pub fell_back: bool,
    /// Why it is not listening although Troupe MCP is on.
    pub error: Option<String>,
    /// What an AI app on this computer runs to connect (`… mcp`).
    pub helper_command: Option<String>,
}

/// Everything Settings → Troupe MCP shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    pub enabled: bool,
    pub allow_approvals: bool,
    /// The saved local port.
    pub port: u16,
    /// The path `/mcp` is served at on this host's web address.
    pub path: String,
    /// `None` on a host without a local listener (plain `troupe-server`).
    pub local: Option<LocalStatus>,
    pub clients: Vec<ConnectedClient>,
    pub activity: Vec<ActivityEntry>,
    /// Whether the caller may change these settings: `false` for a remote
    /// viewer the host lets read only.
    pub can_change: bool,
    /// Why the settings in effect are not saved (they reset when Troupe
    /// restarts); saving them again clears it.
    pub not_saved: Option<String>,
    /// Whether the caller runs on the computer that hosts the local listener,
    /// so an AI app beside it connects through the helper rather than the URL.
    pub same_computer: bool,
}

/// A change from the settings page; fields left out stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsChange {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub allow_approvals: Option<bool>,
    #[serde(default)]
    pub port: Option<u16>,
}

impl SettingsChange {
    /// Whether the change lets connected AI answer permission requests that
    /// it cannot answer under `current`, now or once Troupe MCP is on.
    #[must_use]
    pub fn lets_ai_approve(&self, current: &settings::McpSettings) -> bool {
        let enabled = self.enabled.unwrap_or(current.enabled);
        let allow = self.allow_approvals.unwrap_or(current.allow_approvals);
        let allowed_now = current.enabled && current.allow_approvals;
        allow && (!current.allow_approvals || (enabled && !allowed_now))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlError {
    /// This host has no Troupe MCP settings (not installed at startup).
    Unavailable,
    InvalidPort(u16),
    /// The change is in effect but was not saved.
    NotSaved(String),
}

impl ControlError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "CAPABILITY_UNAVAILABLE",
            Self::InvalidPort(_) => "INVALID_PORT",
            Self::NotSaved(_) => "NOT_SAVED",
        }
    }

    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Unavailable => "Troupe MCP is not available on this host.".to_string(),
            Self::InvalidPort(port) => {
                format!("Port {port} can't be used. Pick a port from {MIN_PORT} to {MAX_PORT}.")
            }
            Self::NotSaved(reason) => format!(
                "The change is in effect but was not saved, so it resets when Troupe restarts: {reason}"
            ),
        }
    }
}

struct Host {
    state_dir: PathBuf,
    /// Whether this host runs the desktop's own listener.
    local_listener: bool,
    /// Whether starting the listener also installs the `troupe` helper
    /// command (off in tests, which must not write to the home directory).
    install_helper: bool,
    /// Why the local listener did not start, until it next starts.
    local_error: Mutex<Option<String>>,
    /// One settings change at a time, so the listener matches the last one.
    applying: tokio::sync::Mutex<()>,
    /// Why the settings in effect are not saved, until a save succeeds: they
    /// reset when Troupe restarts.
    unsaved: Mutex<Option<String>>,
}

static HOST: OnceLock<Host> = OnceLock::new();

/// Load the saved settings from `state_dir` and remember whether this host
/// runs the desktop's local listener. Both binaries call this once at
/// startup, then [`sync`] to start the listener when Troupe MCP is on.
pub fn install(state_dir: &Path, local_listener: bool) {
    settings::install(state_dir);
    if HOST
        .set(Host {
            state_dir: state_dir.to_path_buf(),
            local_listener,
            install_helper: true,
            local_error: Mutex::new(None),
            applying: tokio::sync::Mutex::new(()),
            unsaved: Mutex::new(None),
        })
        .is_err()
    {
        log::warn!("[troupe-mcp] the host was already installed");
    }
}

/// Start or stop the local listener to match the settings. A no-op on a
/// host without one.
pub async fn sync() {
    if let Some(host) = HOST.get() {
        sync_host(host).await;
    }
}

async fn sync_host(host: &Host) {
    if !host.local_listener {
        return;
    }
    let settings = settings::current();
    if !settings.enabled {
        local::listener().stop();
        *host.local_error.lock() = None;
        return;
    }
    match local::listener()
        .start(&host.state_dir, settings.port)
        .await
    {
        Ok(_) => {
            *host.local_error.lock() = None;
            if host.install_helper {
                let discovery = super::discovery::path(&host.state_dir);
                if let Err(error) = shim::install_launcher(&discovery) {
                    log::warn!("[troupe-mcp] the helper was not installed: {error}");
                }
            }
        }
        Err(error) => {
            log::warn!(
                "[troupe-mcp] the local listener did not start: {}",
                error.message()
            );
            *host.local_error.lock() = Some(error.message());
        }
    }
}

/// What the settings page shows now.
///
/// # Errors
/// [`ControlError::Unavailable`] before [`install`].
pub fn status() -> Result<McpStatus, ControlError> {
    let host = HOST.get().ok_or(ControlError::Unavailable)?;
    Ok(status_of(host, settings::current()))
}

fn status_of(host: &Host, settings: McpSettings) -> McpStatus {
    let local = host.local_listener.then(|| {
        let listening = local::listener().listening();
        LocalStatus {
            port: listening.map(|listening| listening.port),
            fell_back: listening.is_some_and(|listening| listening.fell_back),
            error: if settings.enabled && listening.is_none() {
                host.local_error.lock().clone()
            } else {
                None
            },
            helper_command: shim::launcher_path()
                .map(|launcher| format!("{} mcp", launcher.display())),
        }
    });
    let registry = clients::registry();
    McpStatus {
        enabled: settings.enabled,
        allow_approvals: settings.allow_approvals,
        port: settings.port,
        path: MCP_PATH.to_string(),
        local,
        clients: registry.clients(),
        activity: registry.activity(),
        can_change: true,
        same_computer: false,
        not_saved: host.unsaved.lock().clone(),
    }
}

/// Check a change before applying it.
///
/// # Errors
/// [`ControlError::InvalidPort`] for a port outside [`MIN_PORT`]..=[`MAX_PORT`].
pub fn validate(change: &SettingsChange) -> Result<(), ControlError> {
    match change.port {
        Some(port) if !(MIN_PORT..=MAX_PORT).contains(&port) => {
            Err(ControlError::InvalidPort(port))
        }
        _ => Ok(()),
    }
}

/// Apply a change from the settings page, start or stop the local listener
/// to match, and return the new state.
///
/// # Errors
/// The host is not installed, the port is invalid, or the change was not
/// saved (it is in effect regardless).
pub async fn apply(change: SettingsChange) -> Result<McpStatus, ControlError> {
    let host = HOST.get().ok_or(ControlError::Unavailable)?;
    apply_on(host, change).await
}

async fn apply_on(host: &Host, change: SettingsChange) -> Result<McpStatus, ControlError> {
    validate(&change)?;
    let _applying = host.applying.lock().await;
    let before = settings::current();
    let saved = settings::update(|settings| {
        if let Some(enabled) = change.enabled {
            settings.enabled = enabled;
        }
        if let Some(allow) = change.allow_approvals {
            settings.allow_approvals = allow;
        }
        if let Some(port) = change.port {
            settings.port = port;
        }
    });
    let after = settings::current();
    if before.allow_approvals != after.allow_approvals {
        log::info!(
            "[troupe-mcp] connected AI {} answer permission requests",
            if after.allow_approvals {
                "may now"
            } else {
                "may no longer"
            }
        );
    }
    // Also retry a listener that failed to start: saving again is how the
    // user asks for another try once the port is free.
    let stalled = after.enabled && local::listener().listening().is_none();
    if before.enabled != after.enabled || before.port != after.port || stalled {
        sync_host(host).await;
    }
    match saved {
        Ok(_) => {
            *host.unsaved.lock() = None;
            Ok(status_of(host, after))
        }
        Err(reason) => {
            *host.unsaved.lock() = Some(reason.clone());
            Err(ControlError::NotSaved(reason))
        }
    }
}

/// Take an app off the connected list.
///
/// # Errors
/// [`ControlError::Unavailable`] before [`install`].
pub fn forget_client(id: &str) -> Result<McpStatus, ControlError> {
    let host = HOST.get().ok_or(ControlError::Unavailable)?;
    if clients::registry().forget(id) {
        log::info!("[troupe-mcp] took {id} off the connected list");
    }
    Ok(status_of(host, settings::current()))
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
