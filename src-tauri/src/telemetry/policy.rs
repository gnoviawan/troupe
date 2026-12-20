//! The one consent gate. Precedence matches `resolve_update_settings`: an
//! environment off switch beats the files, and the files beat the defaults.

use serde::Serialize;

use super::catalog::Tier;
use super::state::{Choice, TelemetryState};

/// CI markers. Any of them set turns everything off, so CI runs never
/// inflate install counts.
pub const CI_MARKERS: &[&str] = &[
    "CI",
    "GITHUB_ACTIONS",
    "GITLAB_CI",
    "CIRCLECI",
    "BUILDKITE",
    "JENKINS_URL",
    "TEAMCITY_VERSION",
];

/// Why every tier is off, in precedence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffSwitch {
    DoNotTrack,
    TroupeTelemetryOff,
    Ci(&'static str),
    /// `telemetry.enabled: false` in `server-config.json`.
    Config,
}

/// The coarse reason the API reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DisabledBy {
    Env,
    Ci,
    Config,
}

impl OffSwitch {
    pub fn disabled_by(self) -> DisabledBy {
        match self {
            Self::DoNotTrack | Self::TroupeTelemetryOff => DisabledBy::Env,
            Self::Ci(_) => DisabledBy::Ci,
            Self::Config => DisabledBy::Config,
        }
    }

    /// The name logged as `telemetry: disabled by <name>`.
    pub fn label(self) -> &'static str {
        match self {
            Self::DoNotTrack => "DO_NOT_TRACK",
            Self::TroupeTelemetryOff => "TROUPE_TELEMETRY=off",
            Self::Ci(marker) => marker,
            Self::Config => "server-config.json",
        }
    }
}

/// The host-wide off switches, resolved once from the environment (process
/// and login shell) and the server config file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnvSwitches {
    pub off: Option<OffSwitch>,
}

impl EnvSwitches {
    /// `lookup` reads one variable; `config_enabled` is the server config's
    /// `telemetry.enabled`, `None` when the file has no telemetry block.
    pub fn resolve(lookup: impl Fn(&str) -> Option<String>, config_enabled: Option<bool>) -> Self {
        let set = |name: &str| lookup(name).is_some_and(|value| is_set(&value));
        let off = if set("DO_NOT_TRACK") {
            Some(OffSwitch::DoNotTrack)
        } else if lookup("TROUPE_TELEMETRY").is_some_and(|value| is_off(&value)) {
            Some(OffSwitch::TroupeTelemetryOff)
        } else if let Some(marker) = CI_MARKERS.iter().copied().find(|&marker| set(marker)) {
            Some(OffSwitch::Ci(marker))
        } else if config_enabled == Some(false) {
            Some(OffSwitch::Config)
        } else {
            None
        };
        Self { off }
    }
}

/// Non-empty and not a spelled-out "no", so `CI=false` is not CI.
fn is_set(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && !matches!(value.to_ascii_lowercase().as_str(), "0" | "false" | "no")
}

fn is_off(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "off" | "0" | "false" | "no" | "disabled"
    )
}

/// Whether an event of `tier` may leave this host. Before the notice only
/// the anonymous ping goes out; errors need an explicit grant.
pub fn allowed(tier: Tier, state: &TelemetryState, env: &EnvSwitches) -> bool {
    if env.off.is_some() {
        return false;
    }
    match tier {
        Tier::Anonymous => state.anonymous,
        Tier::Usage => state.noticed_at_ms.is_some() && state.usage != Choice::Denied,
        Tier::Errors => state.errors == Choice::Granted,
    }
}
