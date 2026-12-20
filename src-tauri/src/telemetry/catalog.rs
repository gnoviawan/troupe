use std::collections::BTreeMap;

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Anonymous,
    Usage,
    Errors,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Anonymous => "Anonymous ping",
            Self::Usage => "Usage stats",
            Self::Errors => "Error reports",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropType {
    Semver,
    Boolean,
    OneOf(&'static [&'static str]),
}

impl PropType {
    fn to_catalog(self) -> Value {
        match self {
            Self::Semver => "semver".into(),
            Self::Boolean => "boolean".into(),
            Self::OneOf(values) => values.iter().copied().collect(),
        }
    }
}

macro_rules! wire_enum {
    ($name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const VALUES: &'static [&'static str] = &[$($wire),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire),+
                }
            }
        }
    };
}

/// Set on every event so PostHog never creates a person profile.
pub const NO_PERSON_PROFILE: &str = "$process_person_profile";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EventSpec {
    pub name: &'static str,
    pub tier: Tier,
    pub sent_when: &'static str,
    pub sample_rate: f64,
    pub milestone: bool,
    pub properties: &'static [(&'static str, PropType)],
}

const DAILY_PING: EventSpec = EventSpec {
    name: "daily_ping",
    tier: Tier::Anonymous,
    sent_when: "Once per day (UTC)",
    sample_rate: 1.0,
    milestone: true,
    properties: &[
        ("version", PropType::Semver),
        ("os", PropType::OneOf(Os::VALUES)),
        ("arch", PropType::OneOf(Arch::VALUES)),
        ("channel", PropType::OneOf(Channel::VALUES)),
        ("surface", PropType::OneOf(Surface::VALUES)),
    ],
};

const TELEMETRY_OPTED_OUT: EventSpec = EventSpec {
    name: "telemetry_opted_out",
    tier: Tier::Usage,
    sent_when: "Once, when you turn usage stats off",
    sample_rate: 1.0,
    milestone: true,
    properties: &[],
};

pub const CATALOG: &[EventSpec] = &[DAILY_PING, TELEMETRY_OPTED_OUT];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelemetryEvent {
    DailyPing(DailyPing),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(&'static str);

impl Version {
    pub fn current() -> Self {
        Self(env!("CARGO_PKG_VERSION"))
    }
}

wire_enum!(Os {
    Macos => "macos",
    Windows => "windows",
    Linux => "linux",
    Other => "other",
});

impl Os {
    pub fn current() -> Self {
        match std::env::consts::OS {
            "macos" => Self::Macos,
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            _ => Self::Other,
        }
    }
}

wire_enum!(Arch {
    X86_64 => "x86_64",
    Aarch64 => "aarch64",
    Other => "other",
});

impl Arch {
    pub fn current() -> Self {
        match std::env::consts::ARCH {
            "x86_64" => Self::X86_64,
            "aarch64" => Self::Aarch64,
            _ => Self::Other,
        }
    }
}

wire_enum!(Channel {
    Stable => "stable",
    Nightly => "nightly",
});

impl Channel {
    pub fn of(version: Version) -> Self {
        if crate::rune_handoff::is_nightly(version.0) {
            Self::Nightly
        } else {
            Self::Stable
        }
    }
}

wire_enum!(Surface {
    Desktop => "desktop",
    Server => "server",
});

pub fn catalog_json() -> Value {
    let events: BTreeMap<&str, BTreeMap<&str, Value>> = CATALOG
        .iter()
        .map(|spec| {
            let mut keys: BTreeMap<&str, Value> = spec
                .properties
                .iter()
                .map(|(key, ty)| (*key, ty.to_catalog()))
                .collect();
            keys.insert(NO_PERSON_PROFILE, PropType::Boolean.to_catalog());
            (spec.name, keys)
        })
        .collect();
    serde_json::to_value(events).unwrap_or_default()
}

pub fn event_docs_json() -> Value {
    let events: BTreeMap<&str, Value> = CATALOG
        .iter()
        .map(|spec| {
            let docs = serde_json::json!({
                "tier": spec.tier.label(),
                "sent_when": spec.sent_when,
            });
            (spec.name, docs)
        })
        .collect();
    serde_json::to_value(events).unwrap_or_default()
}
