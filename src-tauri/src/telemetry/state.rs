use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
    #[serde(default = "default_true")]
    pub anonymous: bool,
    #[serde(default = "default_granted")]
    pub usage: Choice,
    #[serde(default)]
    pub noticed_at_ms: Option<i64>,
    #[serde(default = "default_undecided")]
    pub errors: Choice,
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

pub fn load_or_create(dir: &Path) -> TelemetryState {
    let path = state_path(dir);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let state = TelemetryState::fresh();
            if let Err(error) = save(dir, &state) {
                tracing::warn!(target: "telemetry", %error, "could not write state.json");
            }
            return state;
        }
        Err(error) => {
            let state = recover("");
            tracing::warn!(
                target: "telemetry",
                %error,
                "state.json unreadable, every tier off until consent is given again"
            );
            return state;
        }
    };
    if let Ok(state) = serde_json::from_str(&text) {
        return state;
    }
    let state = recover(&text);
    let millis = chrono::Utc::now().timestamp_millis();
    let kept = dir.join(format!("{STATE_FILE}.corrupt-{millis}"));
    let kept_note = match std::fs::rename(&path, &kept) {
        Ok(()) => kept.display().to_string(),
        Err(error) => format!("not kept: {error}"),
    };
    tracing::warn!(
        target: "telemetry",
        corrupt_copy = %kept_note,
        install_id_kept = recover_install_id(&text).is_some(),
        "state.json did not parse; kept the fields that did and turned the rest off"
    );
    if let Err(error) = save(dir, &state) {
        tracing::warn!(target: "telemetry", %error, "could not write state.json");
    }
    state
}

/// Rebuilds a state from a file that did not parse. A field that parses is
/// kept; a consent field that does not is off, so a damaged file never
/// turns sending back on.
fn recover(text: &str) -> TelemetryState {
    fn field<T: serde::de::DeserializeOwned>(value: &serde_json::Value, key: &str) -> Option<T> {
        serde_json::from_value(value.get(key)?.clone()).ok()
    }
    let value: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    TelemetryState {
        install_id: recover_install_id(text).unwrap_or_else(InstallId::mint),
        anonymous: field(&value, "anonymous").unwrap_or(false),
        usage: field(&value, "usage").unwrap_or(Choice::Denied),
        noticed_at_ms: field(&value, "noticed_at_ms"),
        errors: field(&value, "errors").unwrap_or(Choice::Undecided),
        last_ping_day: field(&value, "last_ping_day"),
    }
}

/// Scans the raw text, so a trailing comma or a truncated tail still keeps
/// the id and install counts do not grow.
fn recover_install_id(text: &str) -> Option<InstallId> {
    const KEY: &str = "\"install_id\"";
    let after = &text[text.find(KEY)? + KEY.len()..];
    let start = after.find('"')? + 1;
    Uuid::parse_str(after.get(start..start + 36)?)
        .ok()
        .map(InstallId)
}

pub fn save(dir: &Path, state: &TelemetryState) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{STATE_FILE}.tmp"));
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut file = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, state_path(dir))
}
