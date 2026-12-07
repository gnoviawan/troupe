//! Whether Troupe MCP is on, and the local port the desktop listener binds.
//! Saved as `troupe-mcp.json` in the host's state directory; off by default.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The settings file under the host's state directory.
pub const SETTINGS_FILE: &str = "troupe-mcp.json";
/// The local port the desktop listener tries first.
pub const DEFAULT_PORT: u16 = 47821;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Connected AI may answer permission requests. Off by default.
    #[serde(default)]
    pub allow_approvals: bool,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_PORT,
            allow_approvals: false,
        }
    }
}

/// The live switches as one value, so a reader never sees half of a change:
/// bit 0 is "on", bit 1 is "AI may answer permission requests".
static LIVE: AtomicU8 = AtomicU8::new(0);
const LIVE_ENABLED: u8 = 1;
const LIVE_APPROVALS: u8 = 2;
/// The settings in effect. Starts as the defaults; [`install`] loads the
/// saved ones.
static CURRENT: Mutex<McpSettings> = Mutex::new(McpSettings {
    enabled: false,
    port: DEFAULT_PORT,
    allow_approvals: false,
});
/// Where the settings are saved; unset until [`install`], when changes are
/// kept in memory only.
static PATH: OnceLock<PathBuf> = OnceLock::new();

/// Load the saved settings from `state_dir` and make them the host's. Both
/// binaries call this once at startup; a missing or unreadable file reads as
/// off.
pub fn install(state_dir: &Path) -> McpSettings {
    let path = state_dir.join(SETTINGS_FILE);
    let settings = load(&path);
    if PATH.set(path).is_err() {
        log::warn!("[troupe-mcp] settings were already installed");
    }
    *CURRENT.lock() = settings;
    publish(&settings);
    log::info!(
        "[troupe-mcp] {} (local port {})",
        if settings.enabled { "on" } else { "off" },
        settings.port
    );
    settings
}

/// Whether `/mcp` serves requests now.
#[must_use]
pub fn is_enabled() -> bool {
    LIVE.load(Ordering::SeqCst) & LIVE_ENABLED != 0
}

/// Whether connected AI may answer permission requests now.
#[must_use]
/// Approvals count only while Troupe MCP is on, read in the same load.
pub fn approvals_allowed() -> bool {
    LIVE.load(Ordering::SeqCst) == LIVE_ENABLED | LIVE_APPROVALS
}

fn publish(settings: &McpSettings) {
    let mut live = 0;
    if settings.enabled {
        live |= LIVE_ENABLED;
    }
    if settings.allow_approvals {
        live |= LIVE_APPROVALS;
    }
    LIVE.store(live, Ordering::SeqCst);
}

/// The settings in effect.
#[must_use]
pub fn current() -> McpSettings {
    *CURRENT.lock()
}

/// Change and save the settings. The change takes effect at once, even when
/// the file cannot be written.
///
/// # Errors
/// The settings file could not be written.
pub fn update(change: impl FnOnce(&mut McpSettings)) -> Result<McpSettings, String> {
    let settings = {
        let mut current = CURRENT.lock();
        change(&mut current);
        publish(&current);
        *current
    };
    log::info!(
        "[troupe-mcp] settings changed: {} (local port {})",
        if settings.enabled { "on" } else { "off" },
        settings.port
    );
    match PATH.get() {
        Some(path) => save(path, &settings).map(|()| settings),
        None => Ok(settings),
    }
}

fn load(path: &Path) -> McpSettings {
    let mut settings = read(path);
    if !(MIN_PORT..=MAX_PORT).contains(&settings.port) {
        log::warn!(
            "[troupe-mcp] the saved port {} is out of range; using {DEFAULT_PORT}",
            settings.port
        );
        settings.port = DEFAULT_PORT;
    }
    settings
}

/// Lowest port the local listener may use: below it ports need admin rights
/// on most systems.
pub const MIN_PORT: u16 = 1024;
/// Highest port it may use, leaving room for the fallbacks.
pub const MAX_PORT: u16 = u16::MAX - super::local::PORT_FALLBACKS;

fn read(path: &Path) -> McpSettings {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!(
                "[troupe-mcp] the settings file is unreadable, so Troupe MCP stays off: {error}"
            );
            McpSettings::default()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => McpSettings::default(),
        Err(error) => {
            log::warn!("[troupe-mcp] the settings file could not be read, so Troupe MCP stays off: {error}");
            McpSettings::default()
        }
    }
}

fn save(path: &Path, settings: &McpSettings) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    let staging = path.with_extension("json.tmp");
    std::fs::write(&staging, body)
        .and_then(|()| std::fs::rename(&staging, path))
        .map_err(|error| {
            log::warn!("[troupe-mcp] the settings were not saved: {error}");
            error.to_string()
        })
}

#[cfg(test)]
pub(crate) fn set_approvals_for_test(allow: bool) {
    let mut current = CURRENT.lock();
    current.allow_approvals = allow;
    publish(&current);
}

#[cfg(test)]
pub(crate) fn set_enabled_for_test(enabled: bool) {
    let mut current = CURRENT.lock();
    current.enabled = enabled;
    publish(&current);
}

#[cfg(test)]
pub(crate) fn load_for_test(path: &Path) -> McpSettings {
    load(path)
}
