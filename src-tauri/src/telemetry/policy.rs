use serde::Serialize;

use super::catalog::Tier;
use super::state::{Choice, TelemetryState};

pub const CI_MARKERS: &[&str] = &[
    "CI",
    "GITHUB_ACTIONS",
    "GITLAB_CI",
    "CIRCLECI",
    "BUILDKITE",
    "JENKINS_URL",
    "TEAMCITY_VERSION",
    "TF_BUILD",
    "BITBUCKET_BUILD_NUMBER",
    "CODEBUILD_BUILD_ID",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffSwitch {
    DoNotTrack,
    TroupeTelemetryOff,
    Ci(&'static str),
    Config,
}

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

    pub fn variable(self) -> Option<&'static str> {
        match self {
            Self::DoNotTrack => Some("DO_NOT_TRACK"),
            Self::TroupeTelemetryOff => Some("TROUPE_TELEMETRY"),
            Self::Ci(marker) => Some(marker),
            Self::Config => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DoNotTrack => "DO_NOT_TRACK",
            Self::TroupeTelemetryOff => "TROUPE_TELEMETRY=off",
            Self::Ci(marker) => marker,
            Self::Config => "server-config.json",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnvSwitches {
    pub off: Option<OffSwitch>,
}

impl EnvSwitches {
    pub fn resolve(lookup: impl Fn(&str) -> Option<String>, config_off: bool) -> Self {
        let set = |name: &str| lookup(name).is_some_and(|value| is_set(&value));
        let off = if set("DO_NOT_TRACK") {
            Some(OffSwitch::DoNotTrack)
        } else if lookup("TROUPE_TELEMETRY").is_some_and(|value| is_off(&value)) {
            Some(OffSwitch::TroupeTelemetryOff)
        } else if let Some(marker) = CI_MARKERS.iter().copied().find(|&marker| set(marker)) {
            Some(OffSwitch::Ci(marker))
        } else if config_off {
            Some(OffSwitch::Config)
        } else {
            None
        };
        Self { off }
    }
}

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

pub fn allowed(tier: Tier, state: &TelemetryState, env: &EnvSwitches) -> bool {
    if env.off.is_some() {
        return false;
    }
    match tier {
        Tier::Anonymous => state.anonymous,
        Tier::Usage => state.noticed_at_ms.is_some() && state.usage != Choice::Denied,
        Tier::Errors => state.errors == Choice::Granted,
        Tier::Website => false,
    }
}
