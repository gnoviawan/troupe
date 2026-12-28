use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::agent_usage::AgentUsage;
use super::chat_opens::ChatOpens;
use super::client::ClientKind;
pub use super::exception::ExceptionReport;
use super::model_kind::ModelKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Anonymous,
    Usage,
    Errors,
    Website,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Anonymous => "Anonymous ping",
            Self::Usage => "Usage stats",
            Self::Errors => "Error reports",
            Self::Website => "Website visits",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropType {
    Semver,
    Integer,
    Boolean,
    Hex64,
    Slug,
    OneOf(&'static [&'static str]),
    /// `agent:class:stage` of an [`AgentFailure`].
    Fingerprint,
    ExceptionList,
    /// Our own program, for the native frames of an [`ExceptionReport`].
    DebugImages,
    /// Joined with commas, each item one of these.
    ListOf(&'static [&'static str]),
}

impl PropType {
    fn to_catalog(self) -> Value {
        match self {
            Self::Semver => "semver".into(),
            Self::Integer => "integer".into(),
            Self::Boolean => "boolean".into(),
            Self::Hex64 => "hex64".into(),
            Self::Slug => "slug".into(),
            Self::OneOf(values) => values.iter().copied().collect(),
            Self::Fingerprint => "string".into(),
            Self::ExceptionList => "exception_list".into(),
            Self::DebugImages => "debug_images".into(),
            Self::ListOf(values) => serde_json::json!({ "list": values }),
        }
    }
}

macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        $(#[$meta])*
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
pub(super) use wire_enum;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EventSpec {
    pub name: &'static str,
    pub tier: Tier,
    pub sent_when: &'static str,
    pub sample_rate: f64,
    pub milestone: bool,
    pub properties: &'static [(&'static str, PropType)],
}

impl EventSpec {
    pub fn allows(&self, key: &str) -> bool {
        self.properties.iter().any(|(name, _)| *name == key)
    }
}

// Which build an event is about, see `Program`.
const VERSION: (&str, PropType) = ("version", PropType::Semver);
const OS: (&str, PropType) = ("os", PropType::OneOf(Os::VALUES));
const SURFACE: (&str, PropType) = ("surface", PropType::OneOf(Surface::VALUES));

const DAILY_PING: EventSpec = EventSpec {
    name: "daily_ping",
    tier: Tier::Anonymous,
    sent_when: "Once per day (UTC)",
    sample_rate: 1.0,
    milestone: true,
    properties: &[
        VERSION,
        OS,
        ("arch", PropType::OneOf(Arch::VALUES)),
        ("channel", PropType::OneOf(Channel::VALUES)),
        SURFACE,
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
    properties: &[
        VERSION,
        OS,
        SURFACE,
        ("$debug_images", PropType::DebugImages),
        ("$exception_list", PropType::ExceptionList),
        // Absent for the host's own panics.
        ("client", PropType::OneOf(ClientKind::VALUES)),
    ],
};

const AGENT_FAILED: EventSpec = EventSpec {
    name: "agent_failed",
    tier: Tier::Errors,
    sent_when: "When an agent fails to start or stops unexpectedly",
    sample_rate: 1.0,
    milestone: false,
    properties: &[
        VERSION,
        OS,
        SURFACE,
        ("agent", PropType::OneOf(AgentKind::VALUES)),
        ("class", PropType::OneOf(AgentFailureClass::VALUES)),
        ("stage", PropType::OneOf(AgentStage::VALUES)),
        ("fingerprint", PropType::Fingerprint),
    ],
};

const WRITER_UNHEALTHY: EventSpec = EventSpec {
    name: "writer_unhealthy",
    tier: Tier::Errors,
    sent_when: "When Troupe can no longer save a chat to disk",
    sample_rate: 1.0,
    milestone: false,
    properties: &[
        VERSION,
        OS,
        SURFACE,
        ("reason", PropType::OneOf(WriterFailure::VALUES)),
    ],
};

const UPDATE_FAILED: EventSpec = EventSpec {
    name: "update_failed",
    tier: Tier::Errors,
    sent_when: "When troupe-server fails to check for, download or install an update",
    sample_rate: 1.0,
    milestone: false,
    properties: &[
        VERSION,
        OS,
        SURFACE,
        ("stage", PropType::OneOf(UpdateStage::VALUES)),
    ],
};

const fn usage(
    name: &'static str,
    sent_when: &'static str,
    milestone: bool,
    properties: &'static [(&'static str, PropType)],
) -> EventSpec {
    EventSpec {
        name,
        tier: Tier::Usage,
        sent_when,
        sample_rate: 1.0,
        milestone,
        properties,
    }
}

const APP_STARTED: EventSpec = usage(
    "app_started",
    "Each time Troupe starts",
    false,
    &[
        VERSION,
        OS,
        SURFACE,
        ("startup_ms", PropType::Integer),
        ("error_reports", PropType::Boolean),
    ],
);
const INSTALL_FIRST_SEEN: EventSpec = usage(
    "install_first_seen",
    "Once, the first time usage stats are on",
    true,
    &[("first_version", PropType::Semver)],
);
const FIRST_CHAT: EventSpec = usage(
    "first_chat",
    "Once, when you start your first chat",
    true,
    &[],
);
const FIRST_TURN: EventSpec = usage(
    "first_turn",
    "Once, when you send your first prompt",
    true,
    &[],
);
const ACTIVE_DAY: EventSpec = usage(
    "active_day",
    "Once per day (UTC), when you send your first prompt that day",
    true,
    &[],
);
const CHAT_STARTED: EventSpec = usage(
    "chat_started",
    "Each time you start a chat",
    false,
    &[("agent", PropType::OneOf(AgentKind::VALUES))],
);
const MCP_INSTALLED: EventSpec = usage(
    "mcp_installed",
    "Each time you install an MCP server from the catalog or from a chat",
    false,
    &[("source", PropType::OneOf(McpSource::VALUES))],
);
const AUTOMATION_RUN: EventSpec =
    usage("automation_run", "Each time an automation runs", false, &[]);
const DEVICE_PAIRED: EventSpec = usage("device_paired", "Each time you pair a device", false, &[]);
const CONNECT_LINKED: EventSpec = usage(
    "connect_linked",
    "Each time you link this computer to Troupe Connect",
    false,
    &[],
);
const CREW_MEMBER_HIRED: EventSpec = usage(
    "crew_member_hired",
    "Each time you hire a Crew member",
    false,
    &[],
);
const HEARTBEAT: EventSpec = usage(
    "heartbeat",
    "Once a week",
    true,
    &[
        ("terminals_7d", PropType::Integer),
        ("subagents_7d", PropType::Integer),
        ("chats_7d", PropType::Integer),
        ("agents_used", PropType::ListOf(AgentKind::VALUES)),
        ("idle_rss_mb", PropType::Integer),
    ],
);
const AGENT_USAGE_DAILY: EventSpec = usage(
    "agent_usage_daily",
    "Once per day (UTC) for each agent and model used in a finished turn, after that day ends",
    true,
    &[
        ("agent", PropType::OneOf(AgentKind::VALUES)),
        ("model", PropType::OneOf(ModelKind::VALUES)),
        ("turns", PropType::Integer),
        ("tokens_reported", PropType::Boolean),
        ("input_tokens", PropType::Integer),
        ("output_tokens", PropType::Integer),
        ("cache_tokens", PropType::Integer),
        ("thought_tokens", PropType::Integer),
    ],
);

const CHAT_OPENS_DAILY: EventSpec = usage(
    "chat_opens_daily",
    "Once per day (UTC) for each app and app version you opened a chat in, after that day ends",
    true,
    &[
        VERSION,
        OS,
        SURFACE,
        ("client", PropType::OneOf(ClientKind::VALUES)),
        ("opens_0_100ms", PropType::Integer),
        ("opens_100_200ms", PropType::Integer),
        ("opens_200_400ms", PropType::Integer),
        ("opens_400_700ms", PropType::Integer),
        ("opens_700_1000ms", PropType::Integer),
        ("opens_1000_2000ms", PropType::Integer),
        ("opens_2000_5000ms", PropType::Integer),
        ("opens_5000ms_up", PropType::Integer),
    ],
);

const INSTALL_OWNER_OBSERVED: EventSpec = EventSpec {
    name: "install_owner_observed",
    tier: Tier::Usage,
    sent_when: "Once for each link of this computer to Troupe Connect",
    sample_rate: 1.0,
    milestone: true,
    properties: &[("owner_hash", PropType::Hex64)],
};

const ONBOARDING_STEP: EventSpec = EventSpec {
    name: "onboarding_step",
    tier: Tier::Usage,
    sent_when: "Each time you leave an onboarding step forward",
    sample_rate: 1.0,
    milestone: true,
    properties: &[
        ("step", PropType::OneOf(OnboardingStep::VALUES)),
        ("outcome", PropType::OneOf(StepOutcome::VALUES)),
    ],
};

const ACQUISITION_ANSWERED: EventSpec = EventSpec {
    name: "acquisition_answered",
    tier: Tier::Usage,
    sent_when: "Once, if you answer \"How did you hear about Troupe?\" in onboarding",
    sample_rate: 1.0,
    milestone: true,
    properties: &[("source", PropType::OneOf(AcquisitionSource::VALUES))],
};

pub const CATALOG: &[EventSpec] = &[
    DAILY_PING,
    TELEMETRY_OPTED_OUT,
    APP_STARTED,
    INSTALL_FIRST_SEEN,
    FIRST_CHAT,
    FIRST_TURN,
    ACTIVE_DAY,
    CHAT_STARTED,
    MCP_INSTALLED,
    AUTOMATION_RUN,
    DEVICE_PAIRED,
    CONNECT_LINKED,
    CREW_MEMBER_HIRED,
    HEARTBEAT,
    AGENT_USAGE_DAILY,
    CHAT_OPENS_DAILY,
    INSTALL_OWNER_OBSERVED,
    ONBOARDING_STEP,
    ACQUISITION_ANSWERED,
    EXCEPTION,
    AGENT_FAILED,
    WRITER_UNHEALTHY,
    UPDATE_FAILED,
];

const LANDING_VIEWED: EventSpec = EventSpec {
    name: "landing_viewed",
    tier: Tier::Website,
    sent_when: "Each page you open on usetroupe.dev, except the docs",
    sample_rate: 1.0,
    milestone: false,
    properties: &[
        ("page", PropType::OneOf(LandingPage::VALUES)),
        ("utm_source", PropType::Slug),
        ("utm_campaign", PropType::Slug),
    ],
};

const DOWNLOAD_CLICKED: EventSpec = EventSpec {
    name: "download_clicked",
    tier: Tier::Website,
    sent_when: "Each time you click a link to an app download on usetroupe.dev. Links to the releases page do not count",
    sample_rate: 1.0,
    milestone: false,
    properties: &[
        ("page", PropType::OneOf(LandingPage::VALUES)),
        ("os", PropType::OneOf(Os::VALUES)),
        ("channel", PropType::OneOf(Channel::VALUES)),
        ("utm_source", PropType::Slug),
        ("utm_campaign", PropType::Slug),
    ],
};

pub const WEBSITE_EVENTS: &[EventSpec] = &[LANDING_VIEWED, DOWNLOAD_CLICKED];

/// An event the Troupe Connect service sends for a signed-in account, keyed by
/// its owner hash. Hosts never record these; they are listed here so the
/// ingest allowlist and the docs table come from one catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectEventSpec {
    pub name: &'static str,
    pub sent_when: &'static str,
}

pub const CONNECT_TIER_LABEL: &str = "Troupe Connect account";

pub const CONNECT_EVENTS: &[ConnectEventSpec] = &[
    ConnectEventSpec {
        name: "connect_signed_up",
        sent_when: "Once, when you first sign in to Troupe Connect",
    },
    ConnectEventSpec {
        name: "connect_host_linked",
        sent_when: "Each time you link a computer to your Troupe Connect account",
    },
    ConnectEventSpec {
        name: "connect_relay_session_started",
        sent_when: "When you open a computer through the Troupe Connect relay, at most once every 30 minutes per computer",
    },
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
    },
    AppStarted {
        startup_ms: u32,
        /// Whether error reports are on at this start, so that crashes can be
        /// counted against the installs that would report one.
        error_reports: bool,
    },
    InstallFirstSeen { first_version: Version },
    FirstChat,
    FirstTurn,
    ActiveDay,
    ChatStarted { agent: AgentKind },
    McpInstalled { source: McpSource },
    AutomationRun,
    DevicePaired,
    ConnectLinked,
    CrewMemberHired,
    Heartbeat(Heartbeat),
    AgentUsageDaily(AgentUsage),
    ChatOpensDaily(ChatOpens),
    InstallOwnerObserved(OwnerHash),
    OnboardingStep {
        step: OnboardingStep,
        outcome: StepOutcome,
    },
    AcquisitionAnswered(AcquisitionSource),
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
            Self::AppStarted { .. } => &APP_STARTED,
            Self::InstallFirstSeen { .. } => &INSTALL_FIRST_SEEN,
            Self::FirstChat => &FIRST_CHAT,
            Self::FirstTurn => &FIRST_TURN,
            Self::ActiveDay => &ACTIVE_DAY,
            Self::ChatStarted { .. } => &CHAT_STARTED,
            Self::McpInstalled { .. } => &MCP_INSTALLED,
            Self::AutomationRun => &AUTOMATION_RUN,
            Self::DevicePaired => &DEVICE_PAIRED,
            Self::ConnectLinked => &CONNECT_LINKED,
            Self::CrewMemberHired => &CREW_MEMBER_HIRED,
            Self::Heartbeat(_) => &HEARTBEAT,
            Self::AgentUsageDaily(_) => &AGENT_USAGE_DAILY,
            Self::ChatOpensDaily(_) => &CHAT_OPENS_DAILY,
            Self::InstallOwnerObserved(_) => &INSTALL_OWNER_OBSERVED,
            Self::OnboardingStep { .. } => &ONBOARDING_STEP,
            Self::AcquisitionAnswered(_) => &ACQUISITION_ANSWERED,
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
                props.insert("version".into(), ping.version.as_str().into());
                props.insert("os".into(), ping.os.as_str().into());
                props.insert("arch".into(), ping.arch.as_str().into());
                props.insert("channel".into(), ping.channel.as_str().into());
                props.insert("surface".into(), ping.surface.as_str().into());
            }
            Self::AcquisitionAnswered(source) => {
                props.insert("source".into(), source.as_str().into());
            }
            Self::OnboardingStep { step, outcome } => {
                props.insert("step".into(), step.as_str().into());
                props.insert("outcome".into(), outcome.as_str().into());
            }
            Self::InstallOwnerObserved(owner) => {
                props.insert("owner_hash".into(), owner.as_str().into());
            }
            Self::Exception(report) => {
                props.insert("$exception_list".into(), report.exception_list());
                if let Some(images) = report.debug_images() {
                    props.insert("$debug_images".into(), images);
                }
                if let Some(client) = report.client() {
                    props.insert("client".into(), client.as_str().into());
                }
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
            Self::UpdateFailed { stage } => {
                props.insert("stage".into(), stage.as_str().into());
            }
            Self::AppStarted {
                startup_ms,
                error_reports,
            } => {
                props.insert("startup_ms".into(), (*startup_ms).into());
                props.insert("error_reports".into(), (*error_reports).into());
            }
            Self::InstallFirstSeen { first_version } => {
                props.insert("first_version".into(), first_version.as_str().into());
            }
            Self::ChatStarted { agent } => {
                props.insert("agent".into(), agent.as_str().into());
            }
            Self::McpInstalled { source } => {
                props.insert("source".into(), source.as_str().into());
            }
            Self::Heartbeat(totals) => {
                props.insert("terminals_7d".into(), totals.terminals.into());
                props.insert("subagents_7d".into(), totals.subagents.into());
                props.insert("chats_7d".into(), totals.chats.into());
                props.insert("agents_used".into(), totals.agents.to_wire().into());
                if let Some(mb) = totals.idle_rss_mb {
                    props.insert("idle_rss_mb".into(), mb.into());
                }
            }
            Self::AgentUsageDaily(usage) => props = usage.properties(),
            Self::ChatOpensDaily(opens) => {
                props = opens.properties();
                opens.program.add_to(&mut props, self.spec());
            }
            Self::TelemetryOptedOut
            | Self::FirstChat
            | Self::FirstTurn
            | Self::ActiveDay
            | Self::AutomationRun
            | Self::DevicePaired
            | Self::ConnectLinked
            | Self::CrewMemberHired => {}
        }
        props
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Heartbeat {
    pub terminals: u32,
    pub subagents: u32,
    pub chats: u32,
    pub agents: AgentSet,
    pub idle_rss_mb: Option<u32>,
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

impl Ord for AgentKind {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl PartialOrd for AgentKind {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl serde::Serialize for AgentKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for AgentKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = <String as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self::from_wire(&wire).unwrap_or(Self::RegistryOther))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct AgentSet(BTreeSet<AgentKind>);

impl AgentSet {
    pub fn insert(&mut self, agent: AgentKind) {
        self.0.insert(agent);
    }

    pub fn ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.iter().map(|agent| agent.as_str())
    }

    pub fn to_wire(&self) -> String {
        join_within(self.ids(), WIRE_STRING_MAX)
    }
}

/// The ingest Worker rejects a longer string, and with it the whole batch.
pub const WIRE_STRING_MAX: usize = 512;

/// Joins whole ids in the order given and stops at the first one that would
/// pass `max`, so a long list loses its tail instead of the batch.
pub(super) fn join_within<'a>(ids: impl Iterator<Item = &'a str>, max: usize) -> String {
    let mut wire = String::new();
    for id in ids {
        let separator = usize::from(!wire.is_empty());
        if wire.len() + separator + id.len() > max {
            break;
        }
        if separator == 1 {
            wire.push(',');
        }
        wire.push_str(id);
    }
    wire
}

impl FromIterator<AgentKind> for AgentSet {
    fn from_iter<I: IntoIterator<Item = AgentKind>>(agents: I) -> Self {
        Self(agents.into_iter().collect())
    }
}

// Curated first-party shelf ids join this list once a shelf exists. Any
// other registry server is `registry`, so a rare install never names itself.
wire_enum!(McpSource {
    Registry => "registry",
    Custom => "custom",
});

impl McpSource {
    pub fn of_install(from_registry: bool) -> Self {
        if from_registry {
            Self::Registry
        } else {
            Self::Custom
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentFailure {
    pub agent: AgentKind,
    pub class: AgentFailureClass,
    pub stage: AgentStage,
}

impl AgentFailure {
    pub fn fingerprint(self) -> String {
        format!(
            "{}:{}:{}",
            self.agent.as_str(),
            self.class.as_str(),
            self.stage.as_str()
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
            channel: Channel::of(&version),
            version,
            os: Os::current(),
            arch: Arch::current(),
            surface,
        }
    }
}

/// The keyed hash Troupe Connect computes from an account's GitHub user id.
/// Only Connect holds the key, so the host can pass the hash on but never
/// derive it or reverse it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerHash(String);

impl OwnerHash {
    pub fn parse(raw: &str) -> Option<Self> {
        let is_hex64 = raw.len() == 64
            && raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        is_hex64.then(|| Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String")]
pub struct Version(String);

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        Self::parse(&raw).ok_or("not a version")
    }
}

/// What the ingest Worker takes as a `semver`.
pub(super) static VERSION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,8}(?:-(?:alpha|beta|rc|nightly|dev)(?:\.[0-9]{1,8})?)?$",
    )
    .expect("version pattern")
});

/// A stamped build has more after that: `0.8.0-nightly.20261223.45.gabcdef1`,
/// `0.0.0-dispatch.123`.
static STAMPED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^([0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,8})(?:(-(?:alpha|beta|rc|nightly|dev))(?:\.[0-9A-Za-z.-]+)?|-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$",
    )
    .expect("stamped version pattern")
});

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|| Self("0.0.0".into()))
    }

    /// Shortens a stamped version to the part that the ingest takes. `None` for
    /// text that is no version.
    pub fn parse(raw: &str) -> Option<Self> {
        if VERSION_RE.is_match(raw) {
            return Some(Self(raw.to_string()));
        }
        let stamped = STAMPED_RE.captures(raw)?;
        let prerelease = stamped.get(2).map_or("", |tag| tag.as_str());
        Some(Self(format!("{}{prerelease}", &stamped[1])))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

wire_enum!(
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "lowercase")]
    Os {
        Macos => "macos",
        Windows => "windows",
        Linux => "linux",
        Other => "other",
    }
);

impl Os {
    pub fn current() -> Self {
        Self::named(std::env::consts::OS)
    }

    /// By its name in `std::env::consts::OS`.
    pub fn named(name: &str) -> Self {
        match name {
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
    pub fn of(version: &Version) -> Self {
        if crate::rune_handoff::is_nightly(version.as_str()) {
            Self::Nightly
        } else {
            Self::Stable
        }
    }
}

wire_enum!(
    #[derive(Deserialize, schemars::JsonSchema)]
    #[serde(rename_all = "lowercase")]
    AcquisitionSource {
        Github => "github",
        X => "x",
        Youtube => "youtube",
        Friend => "friend",
        Search => "search",
        Newsletter => "newsletter",
        Other => "other",
    }
);

wire_enum!(LandingPage {
    Home => "home",
    Features => "features",
    Pricing => "pricing",
    Faq => "faq",
    Compare => "compare",
    Privacy => "privacy",
    Terms => "terms",
    Testimonials => "testimonials",
    Other => "other",
});

wire_enum!(
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "lowercase")]
    Surface {
        Desktop => "desktop",
        Server => "server",
    }
);

wire_enum!(
    #[derive(serde::Deserialize, schemars::JsonSchema)]
    #[serde(rename_all = "snake_case")]
    OnboardingStep {
        Welcome => "welcome",
        Agents => "agents",
        Privacy => "privacy",
        Project => "project",
    }
);

wire_enum!(
    #[derive(serde::Deserialize, schemars::JsonSchema)]
    #[serde(rename_all = "snake_case")]
    StepOutcome {
        Completed => "completed",
        Skipped => "skipped",
    }
);

fn all_specs() -> impl Iterator<Item = &'static EventSpec> {
    CATALOG.iter().chain(WEBSITE_EVENTS)
}

pub fn catalog_json() -> Value {
    let events: BTreeMap<&str, BTreeMap<&str, Value>> = all_specs()
        .map(|spec| {
            let keys: BTreeMap<&str, Value> = spec
                .properties
                .iter()
                .map(|(key, ty)| (*key, ty.to_catalog()))
                .collect();
            (spec.name, keys)
        })
        .chain(
            CONNECT_EVENTS
                .iter()
                .map(|spec| (spec.name, BTreeMap::new())),
        )
        .collect();
    serde_json::to_value(events).unwrap_or_default()
}

pub fn event_docs_json() -> Value {
    let events: BTreeMap<&str, Value> = all_specs()
        .map(|spec| {
            let docs = serde_json::json!({
                "tier": spec.tier.label(),
                "sent_when": spec.sent_when,
            });
            (spec.name, docs)
        })
        .chain(CONNECT_EVENTS.iter().map(|spec| {
            let docs = serde_json::json!({
                "tier": CONNECT_TIER_LABEL,
                "sent_when": spec.sent_when,
            });
            (spec.name, docs)
        }))
        .collect();
    serde_json::to_value(events).unwrap_or_default()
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
