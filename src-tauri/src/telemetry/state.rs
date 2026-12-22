use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ConsentChange;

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
    /// When error reports were turned on, `None` while they are off. A crash
    /// a client recorded before this is never sent.
    #[serde(default)]
    pub errors_granted_at_ms: Option<i64>,
    #[serde(default)]
    pub last_ping_day: Option<i64>,
    #[serde(default)]
    pub last_active_day: Option<i64>,
    /// `None` until this install first records milestones.
    #[serde(default)]
    pub reached: Option<Reached>,
    /// Changes that answered at least one consent field. Each adds exactly
    /// one, so a client can tell its own changes from another device's.
    #[serde(default)]
    pub consent_count: u64,
    #[serde(default)]
    pub refused_at: RefusedAt,
    #[serde(default)]
    pub acquisition_answered: bool,
}

/// The `consent_count` of the last refusal of each field. 0 is never.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RefusedAt {
    pub anonymous: u64,
    pub usage: u64,
    pub errors: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reached {
    pub install_first_seen: bool,
    pub first_chat: bool,
    pub first_turn: bool,
}

impl Reached {
    /// An install that already holds saved chats when milestones begin has
    /// had its first chat and turn, so an upgrade does not look like a new
    /// activation. `install_first_seen` still leaves.
    pub fn at_first_open(has_saved_chats: bool) -> Self {
        Self {
            install_first_seen: false,
            first_chat: has_saved_chats,
            first_turn: has_saved_chats,
        }
    }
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
            errors_granted_at_ms: None,
            last_ping_day: None,
            last_active_day: None,
            reached: None,
            consent_count: 0,
            refused_at: RefusedAt::default(),
            acquisition_answered: false,
        }
    }

    /// The new ID starts without the old one's milestones, active day and
    /// crashes.
    pub fn reset_install_id(&mut self) {
        self.install_id = InstallId::mint();
        self.reached = Some(Reached::default());
        self.last_active_day = None;
        self.errors_granted_at_ms = None;
    }

    /// Dates a grant that has no date yet. Returns whether that changed anything.
    pub fn date_errors_grant(&mut self, now_ms: i64) -> bool {
        let before = self.errors_granted_at_ms;
        self.errors_granted_at_ms =
            (self.errors == Choice::Granted).then(|| before.unwrap_or(now_ms));
        self.errors_granted_at_ms != before
    }

    pub fn answer(&mut self, usage: bool, errors: bool, now_ms: i64) {
        self.apply(
            &ConsentChange {
                usage: Some(Choice::answered(usage)),
                errors: Some(Choice::answered(errors)),
                noticed: Some(true),
                ..ConsentChange::default()
            },
            now_ms,
        );
    }

    /// Records the notice and the answers. A refusal always applies. A grant
    /// does not when its field was refused after the count the client acted
    /// on. Returns whether a grant was left out for that.
    pub fn apply(&mut self, change: &ConsentChange, now_ms: i64) -> bool {
        if change.noticed == Some(true) {
            self.noticed_at_ms.get_or_insert(now_ms);
        }
        // A count above ours was read before state.json was replaced.
        let acted_on = change
            .consent_count
            .map(|count| if count > self.consent_count { 0 } else { count });
        let refused_since = |refused_at: u64| acted_on.is_some_and(|count| refused_at > count);
        if change.anonymous.is_some() || change.usage.is_some() || change.errors.is_some() {
            self.consent_count += 1;
        }
        let count = self.consent_count;
        let mut left_out = false;
        match change.anonymous {
            Some(false) => {
                self.anonymous = false;
                self.refused_at.anonymous = count;
            }
            Some(true) if refused_since(self.refused_at.anonymous) => left_out = true,
            Some(true) => self.anonymous = true,
            None => {}
        }
        for (kept, refused_at, answer) in [
            (&mut self.usage, &mut self.refused_at.usage, change.usage),
            (&mut self.errors, &mut self.refused_at.errors, change.errors),
        ] {
            match answer {
                Some(Choice::Denied) => {
                    *kept = Choice::Denied;
                    *refused_at = count;
                }
                Some(_) if refused_since(*refused_at) => left_out = true,
                Some(granted) => *kept = granted,
                None => {}
            }
        }
        self.date_errors_grant(now_ms);
        left_out
    }
}

impl Choice {
    pub fn answered(yes: bool) -> Self {
        if yes {
            Self::Granted
        } else {
            Self::Denied
        }
    }
}

pub const STATE_FILE: &str = "state.json";
const CORRUPT_PREFIX: &str = "state.json.corrupt-";

pub fn telemetry_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("telemetry")
}

pub fn state_path(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE)
}

pub struct Loaded {
    pub state: TelemetryState,
    /// False when `state.json` exists but could not be read. The state is a
    /// fail-closed stand-in then, and saving it would replace the real file
    /// that the next start may read.
    pub writable: bool,
}

pub fn load_or_create(dir: &Path) -> Loaded {
    let path = state_path(dir);
    let text = match std::fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let state = TelemetryState::fresh();
            if let Err(error) = save(dir, &state) {
                tracing::warn!(target: "telemetry", %error, "could not write state.json");
            }
            return Loaded {
                state,
                writable: true,
            };
        }
        Err(error) => {
            tracing::warn!(
                target: "telemetry",
                %error,
                "state.json unreadable, every tier off until consent is given again"
            );
            return Loaded {
                state: recover(""),
                writable: false,
            };
        }
    };
    if let Ok(state) = serde_json::from_str(&text) {
        return Loaded {
            state,
            writable: true,
        };
    }
    let state = recover(&text);
    let millis = chrono::Utc::now().timestamp_millis();
    let kept = dir.join(format!("{CORRUPT_PREFIX}{millis}"));
    let kept_note = match std::fs::rename(&path, &kept) {
        Ok(()) => kept.display().to_string(),
        Err(error) => format!("not kept: {error}"),
    };
    tracing::warn!(
        target: "telemetry",
        corrupt_copy = %kept_note,
        install_id_kept = field::<InstallId>(&text, "install_id").is_some(),
        "state.json did not parse; kept the fields that did and turned the rest off"
    );
    if let Err(error) = save(dir, &state) {
        tracing::warn!(target: "telemetry", %error, "could not write state.json");
    }
    Loaded {
        state,
        writable: true,
    }
}

/// Deletes the copies [`load_or_create`] kept of files that did not parse.
pub fn remove_corrupt_copies(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(CORRUPT_PREFIX)
        {
            super::remove_or_warn(&entry.path());
        }
    }
}

/// Rebuilds a state from a file that did not parse. A field that parses is
/// kept; a consent field that does not is off, so a damaged file never
/// turns sending back on.
fn recover(text: &str) -> TelemetryState {
    TelemetryState {
        install_id: field(text, "install_id").unwrap_or_else(InstallId::mint),
        anonymous: field(text, "anonymous").unwrap_or(false),
        usage: field(text, "usage").unwrap_or(Choice::Denied),
        noticed_at_ms: field(text, "noticed_at_ms"),
        errors: field(text, "errors").unwrap_or(Choice::Undecided),
        errors_granted_at_ms: field(text, "errors_granted_at_ms"),
        last_ping_day: field(text, "last_ping_day"),
        last_active_day: field(text, "last_active_day"),
        reached: field(text, "reached"),
        consent_count: field(text, "consent_count").unwrap_or(0),
        refused_at: field(text, "refused_at").unwrap_or_default(),
        acquisition_answered: field(text, "acquisition_answered").unwrap_or(false),
    }
}

fn field<T: serde::de::DeserializeOwned>(text: &str, key: &str) -> Option<T> {
    serde_json::from_value(raw_field(text, key)?).ok()
}

/// Reading one value stops before whatever broken text follows it.
fn raw_field(text: &str, key: &str) -> Option<serde_json::Value> {
    let quoted = format!("\"{key}\"");
    let after_key = &text[text.find(&quoted)? + quoted.len()..];
    let value = after_key.trim_start().strip_prefix(':')?;
    serde_json::Deserializer::from_str(value)
        .into_iter::<serde_json::Value>()
        .next()?
        .ok()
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

pub fn save_answers(
    state_dir: &Path,
    usage: bool,
    errors: bool,
) -> std::io::Result<TelemetryState> {
    let dir = telemetry_dir(state_dir);
    let mut state = load_or_create(&dir).state;
    state.answer(usage, errors, chrono::Utc::now().timestamp_millis());
    save(&dir, &state)?;
    Ok(state)
}
