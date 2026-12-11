//! `mcp-endpoint.json`: where the desktop's Troupe MCP listens and its access
//! token, for the `troupe mcp` helper on the same computer. Written owner-only
//! while the listener runs and removed when it stops, so the helper always
//! finds the current port and token and AI tools need no token in their
//! config.
//!
//! Threat model: any process running as the same OS user can read it and
//! drive agents. That is the same trust boundary as `host-local.token` and the
//! user's own shell.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::web::auth::{self, WebAuthToken};

/// The discovery file under the desktop's state directory.
pub const DISCOVERY_FILE: &str = "mcp-endpoint.json";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("port", &self.port)
            .field("token", &"<redacted>")
            .field("pid", &self.pid)
            .finish()
    }
}

#[must_use]
pub fn path(state_dir: &Path) -> PathBuf {
    state_dir.join(DISCOVERY_FILE)
}

/// Write the discovery file owner-only, replacing the previous one.
///
/// # Errors
/// The file could not be written.
pub fn write(state_dir: &Path, endpoint: &Endpoint) -> Result<(), String> {
    let target = path(state_dir);
    let staging = state_dir.join(format!("{DISCOVERY_FILE}.{}.tmp", std::process::id()));
    crate::web::host_secrets::protect(&target);
    crate::web::host_secrets::protect(&staging);
    let body = serde_json::to_string(endpoint).map_err(|error| error.to_string())?;
    let body = WebAuthToken::new(body).ok_or_else(|| "empty discovery body".to_string())?;
    let _ = std::fs::remove_file(&staging);
    auth::persist_token(&staging, &body)
        .and_then(|()| std::fs::rename(&staging, &target))
        .map_err(|error| {
            let _ = std::fs::remove_file(&staging);
            log::warn!("[troupe-mcp] the discovery file was not written: {error}");
            format!("The helper's discovery file was not written: {error}")
        })
}

/// Remove the discovery file; a missing one is fine.
pub fn remove(state_dir: &Path) {
    match std::fs::remove_file(path(state_dir)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => log::warn!("[troupe-mcp] the discovery file was not removed: {error}"),
    }
}

/// Read a discovery file, `None` when it is missing or unreadable.
#[must_use]
pub fn read(file: &Path) -> Option<Endpoint> {
    let bytes = std::fs::read(file).ok()?;
    serde_json::from_slice(&bytes).ok()
}
