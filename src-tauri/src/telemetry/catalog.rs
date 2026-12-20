//! The closed set of events Troupe may send. Every outbound byte is built
//! from a [`TelemetryEvent`], and every property value is an enum or a
//! number: no variant carries a free string, so no path, prompt, repo name,
//! hostname, email or token can reach the wire. Later PRs add variants and
//! re-bless `infra/telemetry/src/catalog.json`; they never add a second path.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// Consent tier of an event. [`super::policy::allowed`] decides per tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// The daily ping: no install id, a fresh random `distinct_id` per send.
    Anonymous,
    /// Pseudonymous feature usage keyed by the install id.
    Usage,
    /// Crash and error reports. Opt-in only.
    Errors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropType {
    String,
    Boolean,
}

impl PropType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Boolean => "boolean",
        }
    }
}

/// Set on every event so PostHog never creates a person profile.
pub const NO_PERSON_PROFILE: &str = "$process_person_profile";

/// The catalog row for one event: its wire name, tier, rate controls and
/// allowed property keys. The blessed `catalog.json` is rendered from
/// [`CATALOG`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EventSpec {
    pub name: &'static str,
    pub tier: Tier,
    /// Fraction of events kept, `1.0` keeps all.
    pub sample_rate: f64,
    /// Milestones bypass the burst cap and sampling.
    pub milestone: bool,
    pub properties: &'static [(&'static str, PropType)],
}

const DAILY_PING: EventSpec = EventSpec {
    name: "daily_ping",
    tier: Tier::Anonymous,
    sample_rate: 1.0,
    milestone: true,
    properties: &[
        ("version", PropType::String),
        ("os", PropType::String),
        ("arch", PropType::String),
        ("channel", PropType::String),
        ("surface", PropType::String),
    ],
};

const TELEMETRY_OPTED_OUT: EventSpec = EventSpec {
    name: "telemetry_opted_out",
    tier: Tier::Usage,
    sample_rate: 1.0,
    milestone: true,
    properties: &[],
};

pub const CATALOG: &[EventSpec] = &[DAILY_PING, TELEMETRY_OPTED_OUT];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelemetryEvent {
    DailyPing(DailyPing),
    /// The last usage event an install sends after turning usage off.
    TelemetryOptedOut,
}

impl TelemetryEvent {
    pub fn spec(&self) -> &'static EventSpec {
        match self {
            Self::DailyPing(_) => &DAILY_PING,
            Self::TelemetryOptedOut => &TELEMETRY_OPTED_OUT,
        }
    }

    pub fn name(&self) -> &'static str {
        self.spec().name
    }

    pub fn tier(&self) -> Tier {
        self.spec().tier
    }

    /// The event's properties, including [`NO_PERSON_PROFILE`].
    pub fn properties(&self) -> Map<String, Value> {
        let mut props = Map::new();
        match self {
            Self::DailyPing(ping) => {
                props.insert("version".into(), ping.version.0.into());
                props.insert("os".into(), ping.os.as_str().into());
                props.insert("arch".into(), ping.arch.as_str().into());
                props.insert("channel".into(), ping.channel.as_str().into());
                props.insert("surface".into(), ping.surface.as_str().into());
            }
            Self::TelemetryOptedOut => {}
        }
        props.insert(NO_PERSON_PROFILE.into(), false.into());
        props
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailyPing {
    pub version: Version,
    pub os: Os,
    pub arch: Arch,
    pub channel: Channel,
    pub surface: Surface,
}

impl DailyPing {
    pub fn current(surface: Surface) -> Self {
        let version = Version::current();
        Self {
            version,
            os: Os::current(),
            arch: Arch::current(),
            channel: Channel::of(version),
            surface,
        }
    }
}

/// This build's version. Only [`Version::current`] makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(&'static str);

impl Version {
    pub fn current() -> Self {
        Self(env!("CARGO_PKG_VERSION"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Macos,
    Windows,
    Linux,
    Other,
}

impl Os {
    pub fn current() -> Self {
        match std::env::consts::OS {
            "macos" => Self::Macos,
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            _ => Self::Other,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
    Other,
}

impl Arch {
    pub fn current() -> Self {
        match std::env::consts::ARCH {
            "x86_64" => Self::X86_64,
            "aarch64" => Self::Aarch64,
            _ => Self::Other,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Nightly,
}

impl Channel {
    pub fn of(version: Version) -> Self {
        if crate::rune_handoff::is_nightly(version.0) {
            Self::Nightly
        } else {
            Self::Stable
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Nightly => "nightly",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Desktop,
    Server,
}

impl Surface {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Server => "server",
        }
    }
}

/// The blessed catalog: event name to its allowed property keys and types,
/// sorted so the file is byte-stable.
pub fn catalog_json() -> Value {
    let events: BTreeMap<&str, BTreeMap<&str, &str>> = CATALOG
        .iter()
        .map(|spec| {
            let mut keys: BTreeMap<&str, &str> = spec
                .properties
                .iter()
                .map(|(key, ty)| (*key, ty.as_str()))
                .collect();
            keys.insert(NO_PERSON_PROFILE, PropType::Boolean.as_str());
            (spec.name, keys)
        })
        .collect();
    serde_json::to_value(events).unwrap_or_default()
}
