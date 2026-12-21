use std::collections::BTreeMap;

use serde_json::{Map, Value};

pub use super::exception::ExceptionReport;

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
    OneOf(&'static [&'static str]),
    /// Built from catalog enums only, never from free text.
    Text,
    /// PostHog's `$exception_list`: scrubbed messages and stack frames.
    ExceptionList,
}

impl PropType {
    fn to_catalog(self) -> Value {
        match self {
            Self::Semver => "semver".into(),
            Self::OneOf(values) => values.iter().copied().collect(),
            Self::Text => "string".into(),
            Self::ExceptionList => "exception_list".into(),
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

            pub fn from_wire(wire: &str) -> Option<Self> {
                match wire {
                    $($wire => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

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
    sent_when: "Each time you turn usage stats off after the notice",
    sample_rate: 1.0,
    milestone: true,
    properties: &[],
};

const EXCEPTION: EventSpec = EventSpec {
    name: "$exception",
    tier: Tier::Errors,
    sent_when: "When Troupe crashes or hits an error, including in the app window",
    sample_rate: 1.0,
    milestone: false,
    properties: &[("$exception_list", PropType::ExceptionList)],
};

const AGENT_FAILED: EventSpec = EventSpec {
    name: "agent_failed",
    tier: Tier::Errors,
    sent_when: "When an agent fails to start or stops unexpectedly",
    sample_rate: 1.0,
    milestone: false,
    properties: &[
        ("agent", PropType::OneOf(AgentKind::VALUES)),
        ("class", PropType::OneOf(AgentFailureClass::VALUES)),
        ("stage", PropType::OneOf(AgentStage::VALUES)),
        ("fingerprint", PropType::Text),
    ],
};

const WRITER_UNHEALTHY: EventSpec = EventSpec {
    name: "writer_unhealthy",
    tier: Tier::Errors,
    sent_when: "When Troupe can no longer save a chat to disk",
    sample_rate: 1.0,
    milestone: false,
    properties: &[("reason", PropType::OneOf(WriterFailure::VALUES))],
};

const UPDATE_FAILED: EventSpec = EventSpec {
    name: "update_failed",
    tier: Tier::Errors,
    sent_when: "When troupe-server fails to check for, download or install an update",
    sample_rate: 1.0,
    milestone: false,
    properties: &[
        ("stage", PropType::OneOf(UpdateStage::VALUES)),
        ("surface", PropType::OneOf(Surface::VALUES)),
    ],
};

pub const CATALOG: &[EventSpec] = &[
    DAILY_PING,
    TELEMETRY_OPTED_OUT,
    EXCEPTION,
    AGENT_FAILED,
    WRITER_UNHEALTHY,
    UPDATE_FAILED,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelemetryEvent {
    DailyPing(DailyPing),
    TelemetryOptedOut,
    Exception(ExceptionReport),
    AgentFailed(AgentFailure),
    WriterUnhealthy {
        reason: WriterFailure,
    },
    UpdateFailed {
        stage: UpdateStage,
        surface: Surface,
    },
}

impl TelemetryEvent {
    pub fn spec(&self) -> &'static EventSpec {
        match self {
            Self::DailyPing(_) => &DAILY_PING,
            Self::TelemetryOptedOut => &TELEMETRY_OPTED_OUT,
            Self::Exception(_) => &EXCEPTION,
            Self::AgentFailed(_) => &AGENT_FAILED,
            Self::WriterUnhealthy { .. } => &WRITER_UNHEALTHY,
            Self::UpdateFailed { .. } => &UPDATE_FAILED,
        }
    }

    pub fn name(&self) -> &'static str {
        self.spec().name
    }

    pub fn tier(&self) -> Tier {
        self.spec().tier
    }

    /// No `$` keys: the ingest Worker sets PostHog's `$process_person_profile`
    /// and `$geoip_disable` itself and rejects events that carry them.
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
            Self::Exception(report) => {
                props.insert("$exception_list".into(), report.exception_list());
            }
            Self::AgentFailed(failure) => {
                props.insert("agent".into(), failure.agent.as_str().into());
                props.insert("class".into(), failure.class.as_str().into());
                props.insert("stage".into(), failure.stage.as_str().into());
                props.insert("fingerprint".into(), failure.fingerprint().into());
            }
            Self::WriterUnhealthy { reason } => {
                props.insert("reason".into(), reason.as_str().into());
            }
            Self::UpdateFailed { stage, surface } => {
                props.insert("stage".into(), stage.as_str().into());
                props.insert("surface".into(), surface.as_str().into());
            }
        }
        props
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentFailure {
    pub agent: AgentKind,
    pub class: AgentFailureClass,
    pub stage: AgentStage,
}

impl AgentFailure {
    /// One PostHog group per failure kind.
    pub fn fingerprint(self) -> String {
        format!(
            "{}:{}:{}",
            self.agent.as_str(),
            self.class.as_str(),
            self.stage.as_str()
        )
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
            let keys: BTreeMap<&str, Value> = spec
                .properties
                .iter()
                .map(|(key, ty)| (*key, ty.to_catalog()))
                .collect();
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

wire_enum!(AgentKind {
    AmpAcp => "amp-acp",
    AntigravityAcp => "antigravity-acp",
    Auggie => "auggie",
    Autohand => "autohand",
    Bob => "bob",
    ClaudeAcp => "claude-acp",
    Cline => "cline",
    CodebuddyCode => "codebuddy-code",
    CodexAcp => "codex-acp",
    CortexCode => "cortex-code",
    CorustAgent => "corust-agent",
    CrowCli => "crow-cli",
    Cursor => "cursor",
    Deepagents => "deepagents",
    Devin => "devin",
    Dimcode => "dimcode",
    Dirac => "dirac",
    FactoryDroid => "factory-droid",
    FastAgent => "fast-agent",
    Gemini => "gemini",
    GithubCopilotCli => "github-copilot-cli",
    GitlabDuo => "gitlab-duo",
    GlmAcpAgent => "glm-acp-agent",
    Goose => "goose",
    GrokBuild => "grok-build",
    Harn => "harn",
    Hermes => "hermes",
    Junie => "junie",
    Kilo => "kilo",
    Kimchi => "kimchi",
    Kimi => "kimi",
    KimiCode => "kimi-code",
    Kiro => "kiro",
    MinimaxCode => "minimax-code",
    MinionCode => "minion-code",
    MistralVibe => "mistral-vibe",
    MuseCode => "muse-code",
    Nova => "nova",
    OhMyPi => "oh-my-pi",
    Opencode => "opencode",
    PiAcp => "pi-acp",
    Poolside => "poolside",
    Qoder => "qoder",
    QwenCode => "qwen-code",
    Sigit => "sigit",
    Stakpak => "stakpak",
    Vtcode => "vtcode",
    RegistryOther => "registry_other",
    Custom => "custom",
});

impl AgentKind {
    pub const REGISTRY_PREFIX: &'static str = "acp-registry:";

    /// A registry agent this list does not name is `registry_other`; an
    /// agent the user configured by command is `custom`.
    pub fn of_config_id(config_id: Option<&str>) -> Self {
        let Some(id) = config_id.and_then(|id| id.strip_prefix(Self::REGISTRY_PREFIX)) else {
            return Self::Custom;
        };
        match Self::from_wire(id) {
            Some(Self::RegistryOther | Self::Custom) | None => Self::RegistryOther,
            Some(kind) => kind,
        }
    }
}

wire_enum!(AgentFailureClass {
    Unavailable => "unavailable",
    StartFailed => "start_failed",
    Timeout => "timeout",
    Protocol => "protocol",
    Error => "error",
    Crashed => "crashed",
});

wire_enum!(AgentStage {
    Spawn => "spawn",
    Initialize => "initialize",
    SessionNew => "session_new",
    Running => "running",
});

wire_enum!(WriterFailure {
    DiskFull => "disk_full",
    Io => "io",
    Other => "other",
});

wire_enum!(UpdateStage {
    Check => "check",
    Download => "download",
    Install => "install",
});
