//! Per-host consent and identity, kept in `<state>/telemetry/state.json`.
//! Never in the shared `AppSettings`: settings sync across devices, and
//! consent belongs to the host that sends.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A fresh v4 id minted for telemetry only. It is never the host identity
/// id, which Connect and paired devices can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstallId(Uuid);

impl InstallId {
    pub fn mint() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn to_wire(self) -> String {
        self.0.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "TelemetryChoice")]
pub enum Choice {
    Undecided,
    Granted,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryState {
    pub install_id: InstallId,
    /// The anonymous daily ping, on by default.
    #[serde(default = "default_true")]
    pub anonymous: bool,
    /// Usage stats, on by default but held until the notice was shown.
    #[serde(default = "default_granted")]
    pub usage: Choice,
    /// When the host showed its one-time notice. Usage waits for it.
    #[serde(default)]
    pub noticed_at_ms: Option<i64>,
    /// Error reports, opt-in.
    #[serde(default = "default_undecided")]
    pub errors: Choice,
    /// UTC day number (days since the epoch) of the last delivered or
    /// spooled daily ping.
    #[serde(default)]
    pub last_ping_day: Option<i64>,
}

fn default_true() -> bool {
    true
}

fn default_granted() -> Choice {
    Choice::Granted
}

fn default_undecided() -> Choice {
    Choice::Undecided
}

impl TelemetryState {
    pub fn fresh() -> Self {
        Self {
            install_id: InstallId::mint(),
            anonymous: true,
            usage: Choice::Granted,
            noticed_at_ms: None,
            errors: Choice::Undecided,
            last_ping_day: None,
        }
    }
}

pub const STATE_FILE: &str = "state.json";

pub fn state_path(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE)
}

/// Read the state, or mint and persist a fresh one when the file is absent
/// or unreadable. A corrupt file is replaced rather than wedging telemetry,
/// which costs one new install id.
pub fn load_or_create(dir: &Path) -> TelemetryState {
    let path = state_path(dir);
    match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(state) => return state,
            Err(error) => tracing::warn!(
                target: "telemetry",
                %error,
                "state.json unreadable, minting a new install id"
            ),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(
            target: "telemetry",
            %error,
            "state.json unreadable, minting a new install id"
        ),
    }
    let state = TelemetryState::fresh();
    if let Err(error) = save(dir, &state) {
        tracing::warn!(target: "telemetry", %error, "could not write state.json");
    }
    state
}

/// Atomic write (`tmp` + rename), owner-only on unix.
pub fn save(dir: &Path, state: &TelemetryState) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{STATE_FILE}.tmp"));
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, state_path(dir))
}
