use std::collections::BTreeSet;
use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use serde_json::{json, Value};

use super::agent_usage::{AgentUsage, TokenCounts};
use super::catalog::{
    catalog_json, event_docs_json, join_within, AcquisitionSource, AgentFailure, AgentFailureClass,
    AgentKind, AgentSet, AgentStage, Arch, Channel, DailyPing, ExceptionReport, Heartbeat,
    McpSource, OnboardingStep, Os, OwnerHash, StepOutcome, Surface, TelemetryEvent, Tier,
    UpdateStage, Version, WriterFailure, CATALOG, VERSION_RE, WEBSITE_EVENTS, WIRE_STRING_MAX,
};
use super::chat_opens::ChatOpens;
use super::client::ClientKind;
use super::debug_image::DebugImage;
use super::exception::FrontendError;
use super::model_kind::ModelKind;
use super::program::Program;
use super::sender::{batch_body, Queued};
use super::state::InstallId;

fn repo_file(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
}

/// Compares parsed JSON, since Biome owns the files' formatting.
fn assert_blessed(path: PathBuf, expected: Value) {
    if std::env::var_os("TROUPE_TELEMETRY_BLESS").is_some() {
        let text = format!("{}\n", serde_json::to_string_pretty(&expected).unwrap());
        std::fs::write(&path, text).unwrap();
    }
    let actual: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    assert_eq!(
        actual,
        expected,
        "{} is stale. Re-bless with TROUPE_TELEMETRY_BLESS=1 cargo test telemetry::catalog_tests",
        path.display()
    );
}

#[test]
fn the_blessed_catalog_matches_the_event_enum() {
    assert_blessed(
        repo_file("infra/telemetry/src/catalog.json"),
        catalog_json(),
    );
}

#[test]
fn the_blessed_event_docs_match_the_event_enum() {
    assert_blessed(
        repo_file("scripts/telemetry/event-docs.json"),
        event_docs_json(),
    );
}

#[test]
fn the_event_docs_name_each_tier_and_when_it_is_sent() {
    let docs = event_docs_json();
    let only = |names: &[&str]| -> Value {
        names
            .iter()
            .map(|name| ((*name).to_string(), docs[*name].clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    assert_eq!(
        only(&[
            "daily_ping",
            "telemetry_opted_out",
            "$exception",
            "agent_failed",
            "writer_unhealthy",
            "update_failed",
            "connect_host_linked",
            "connect_relay_session_started",
            "connect_signed_up",
            "install_owner_observed",
            "onboarding_step",
            "acquisition_answered",
            "download_clicked",
            "landing_viewed",
        ]),
        json!({
            "connect_host_linked": {
                "tier": "Troupe Connect account",
                "sent_when": "Each time you link a computer to your Troupe Connect account",
            },
            "connect_relay_session_started": {
                "tier": "Troupe Connect account",
                "sent_when": "When you open a computer through the Troupe Connect relay, at most once every 30 minutes per computer",
            },
            "connect_signed_up": {
                "tier": "Troupe Connect account",
                "sent_when": "Once, when you first sign in to Troupe Connect",
            },
            "acquisition_answered": {
                "tier": "Usage stats",
                "sent_when": "Once, if you answer \"How did you hear about Troupe?\" in onboarding",
            },
            "daily_ping": { "tier": "Anonymous ping", "sent_when": "Once per day (UTC)" },
            "install_owner_observed": {
                "tier": "Usage stats",
                "sent_when": "Once for each link of this computer to Troupe Connect",
            },
            "download_clicked": {
                "tier": "Website visits",
                "sent_when": "Each time you click a link to an app download on usetroupe.dev. Links to the releases page do not count",
            },
            "landing_viewed": {
                "tier": "Website visits",
                "sent_when": "Each page you open on usetroupe.dev, except the docs",
            },
            "telemetry_opted_out": {
                "tier": "Usage stats",
                "sent_when": "Each time you turn usage stats off after the notice",
            },
            "$exception": {
                "tier": "Error reports",
                "sent_when": "When Troupe crashes or hits an error, including in the app window",
            },
            "agent_failed": {
                "tier": "Error reports",
                "sent_when": "When an agent fails to start or stops unexpectedly",
            },
            "writer_unhealthy": {
                "tier": "Error reports",
                "sent_when": "When Troupe can no longer save a chat to disk",
            },
            "update_failed": {
                "tier": "Error reports",
                "sent_when": "When troupe-server fails to check for, download or install an update",
            },
            "onboarding_step": {
                "tier": "Usage stats",
                "sent_when": "Each time you leave an onboarding step forward",
            },
        })
    );
}

#[test]
fn the_catalog_lists_each_plain_event_with_exactly_its_properties() {
    let catalog = catalog_json();
    assert_eq!(
        json!({
            "daily_ping": catalog["daily_ping"],
            "telemetry_opted_out": catalog["telemetry_opted_out"],
            "connect_host_linked": catalog["connect_host_linked"],
            "connect_relay_session_started": catalog["connect_relay_session_started"],
            "connect_signed_up": catalog["connect_signed_up"],
            "install_owner_observed": catalog["install_owner_observed"],
            "onboarding_step": catalog["onboarding_step"],
            "acquisition_answered": catalog["acquisition_answered"],
            "download_clicked": catalog["download_clicked"],
            "landing_viewed": catalog["landing_viewed"],
        }),
        json!({
            "connect_host_linked": {},
            "connect_relay_session_started": {},
            "connect_signed_up": {},
            "acquisition_answered": {
                "source": ["github", "x", "youtube", "friend", "search", "newsletter", "other"],
            },
            "daily_ping": {
                "arch": ["x86_64", "aarch64", "other"],
                "channel": ["stable", "nightly"],
                "os": ["macos", "windows", "linux", "other"],
                "surface": ["desktop", "server"],
                "version": "semver",
            },
            "install_owner_observed": { "owner_hash": "hex64" },
            "download_clicked": {
                "channel": ["stable", "nightly"],
                "os": ["macos", "windows", "linux", "other"],
                "page": [
                    "home", "features", "pricing", "faq", "compare", "privacy", "terms",
                    "testimonials", "other",
                ],
                "utm_campaign": "slug",
                "utm_source": "slug",
            },
            "landing_viewed": {
                "page": [
                    "home", "features", "pricing", "faq", "compare", "privacy", "terms",
                    "testimonials", "other",
                ],
                "utm_campaign": "slug",
                "utm_source": "slug",
            },
            "telemetry_opted_out": {},
            "onboarding_step": {
                "step": ["welcome", "agents", "privacy", "project"],
                "outcome": ["completed", "skipped"],
            },
        })
    );
}

const OWNER_HASH: &str = "8f3b2a1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a";

#[test]
fn website_events_are_never_host_events() {
    for spec in WEBSITE_EVENTS {
        assert_eq!(spec.tier, Tier::Website, "{}", spec.name);
        assert!(
            CATALOG.iter().all(|host| host.name != spec.name),
            "{} is in both lists",
            spec.name
        );
    }
    assert!(CATALOG.iter().all(|spec| spec.tier != Tier::Website));
}

#[test]
fn the_onboarding_answer_parses_only_listed_sources() {
    for wire in AcquisitionSource::VALUES {
        let source: AcquisitionSource = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(source.as_str(), *wire);
    }
    for unlisted in ["tiktok", "YouTube", "", "https://example.com"] {
        let parsed = serde_json::from_value::<AcquisitionSource>(json!(unlisted));
        assert!(parsed.is_err(), "{unlisted}");
    }
}

fn client_error() -> ExceptionReport {
    let error = FrontendError {
        client: Some(ClientKind::RuneWeb),
        source: Some("window.onerror"),
        message: "boom",
        ..FrontendError::default()
    };
    ExceptionReport::frontend(&error, false).unwrap()
}

fn samples() -> Vec<TelemetryEvent> {
    vec![
        TelemetryEvent::DailyPing(DailyPing::current(Surface::Server)),
        TelemetryEvent::TelemetryOptedOut,
        TelemetryEvent::Exception(ExceptionReport::panic(
            "boom",
            "src/lib.rs:1:1",
            "   0:     0x1010 - app::run",
            Some(&DebugImage {
                debug_id: "eec1180a-1c32-ec49-8790-5d1c135c457e".into(),
                load_address: 0x1000,
                size: 0x100,
            }),
        )),
        TelemetryEvent::AgentFailed(AgentFailure {
            agent: AgentKind::ClaudeAcp,
            class: AgentFailureClass::Timeout,
            stage: AgentStage::Initialize,
        }),
        TelemetryEvent::WriterUnhealthy {
            reason: WriterFailure::DiskFull,
        },
        TelemetryEvent::UpdateFailed {
            stage: UpdateStage::Check,
        },
        TelemetryEvent::AppStarted {
            startup_ms: 420,
            error_reports: false,
        },
        TelemetryEvent::InstallFirstSeen {
            first_version: Version::current(),
        },
        TelemetryEvent::FirstChat,
        TelemetryEvent::FirstTurn,
        TelemetryEvent::ActiveDay,
        TelemetryEvent::ChatStarted {
            agent: AgentKind::ClaudeAcp,
        },
        TelemetryEvent::McpInstalled {
            source: McpSource::Registry,
        },
        TelemetryEvent::AutomationRun,
        TelemetryEvent::DevicePaired,
        TelemetryEvent::ConnectLinked,
        TelemetryEvent::CrewMemberHired,
        TelemetryEvent::Heartbeat(Heartbeat {
            idle_rss_mb: Some(120),
            ..Heartbeat::default()
        }),
        TelemetryEvent::AgentUsageDaily(AgentUsage {
            agent: AgentKind::ClaudeAcp,
            model: ModelKind::Default,
            turns: 3,
            tokens: Some(TokenCounts {
                thought: 1,
                ..TokenCounts::default()
            }),
        }),
        TelemetryEvent::InstallOwnerObserved(OwnerHash::parse(OWNER_HASH).unwrap()),
        TelemetryEvent::OnboardingStep {
            step: OnboardingStep::Privacy,
            outcome: StepOutcome::Completed,
        },
        TelemetryEvent::ChatOpensDaily(ChatOpens::none(
            ClientKind::ReactWeb,
            Program::current(Surface::Server),
        )),
        TelemetryEvent::Exception(client_error()),
        TelemetryEvent::AcquisitionAnswered(AcquisitionSource::Youtube),
    ]
}

#[test]
fn the_error_events_are_error_reports_keyed_by_the_install_id() {
    let install_id = InstallId::mint();
    for event in samples().into_iter().skip(2).take(4) {
        assert_eq!(event.tier(), Tier::Errors, "{}", event.name());
        assert!(
            !event.spec().milestone,
            "{} must pass the limiter",
            event.name()
        );
        let queued = Queued::new(event, install_id, Utc::now());
        assert_eq!(queued.distinct_id, install_id.to_wire());
    }
}

#[test]
fn the_error_rows_list_their_property_types() {
    let catalog = catalog_json();
    assert_eq!(
        catalog["$exception"],
        json!({
            "$debug_images": "debug_images",
            "$exception_list": "exception_list",
            "client": ["react-web", "react-desktop", "rune-web", "rune-desktop"],
            "os": ["macos", "windows", "linux", "other"],
            "surface": ["desktop", "server"],
            "version": "semver",
        })
    );
    assert_eq!(catalog["agent_failed"]["fingerprint"], json!("string"));
    assert_eq!(
        catalog["agent_failed"]["stage"],
        json!(["spawn", "initialize", "session_new", "running"])
    );
    assert_eq!(
        catalog["writer_unhealthy"],
        json!({
            "os": ["macos", "windows", "linux", "other"],
            "reason": ["disk_full", "io", "other"],
            "surface": ["desktop", "server"],
            "version": "semver",
        })
    );
    assert_eq!(
        catalog["update_failed"],
        json!({
            "os": ["macos", "windows", "linux", "other"],
            "stage": ["check", "download", "install"],
            "surface": ["desktop", "server"],
            "version": "semver",
        })
    );
}

const EVENTS_WITH_A_PROGRAM: [&str; 6] = [
    "$exception",
    "agent_failed",
    "app_started",
    "chat_opens_daily",
    "update_failed",
    "writer_unhealthy",
];

#[test]
fn the_health_events_name_their_program_with_the_types_of_the_ping() {
    let catalog = catalog_json();
    let ping = &catalog["daily_ping"];
    for event in EVENTS_WITH_A_PROGRAM {
        for key in ["version", "os", "surface"] {
            assert_eq!(catalog[event][key], ping[key], "{event} {key}");
        }
    }
    let others = CATALOG.iter().filter(|spec| {
        spec.name != "daily_ping" && !EVENTS_WITH_A_PROGRAM.contains(&spec.name)
    });
    for spec in others {
        assert!(!spec.allows("version"), "{}", spec.name);
    }
    assert_eq!(catalog["app_started"]["error_reports"], "boolean");
}

fn queued_by(version: &str, event: TelemetryEvent) -> Value {
    let program = Program {
        version: Version::parse(version),
        ..Program::current(Surface::Server)
    };
    let queued = Queued {
        program,
        ..Queued::new(event, InstallId::mint(), Utc::now())
    };
    queued.to_wire()["properties"].clone()
}

#[test]
fn the_version_never_changes_how_an_error_is_grouped() {
    for event in samples() {
        if event.tier() != Tier::Errors {
            continue;
        }
        let mut older = queued_by("0.8.0", event.clone());
        let newer = queued_by("0.9.0", event);
        assert_ne!(older, newer);
        older["version"] = newer["version"].clone();
        assert_eq!(older, newer, "the version is one property and nothing else");
    }
}

#[test]
fn a_version_parses_only_in_the_form_the_ingest_takes() {
    for good in ["0.7.0", "0.8.1234", "1.0.0-rc.2", "0.0.1", "1.2.3-nightly"] {
        let version = Version::parse(good);
        assert_eq!(version.as_ref().map(Version::as_str), Some(good));
    }
    for bad in [
        "",
        "0.8",
        "v0.8.0",
        "0.8.0 ",
        "0.8.0\n",
        "0.8.0 alice",
        "0.8.0-",
        "0.8.0-/home/alice",
        "0.8.0-nightly.20261223/alice",
        "123456.0.0",
        "123456.0.0-nightly.20261223.45.gabcdef1",
        "unknown build",
        "/home/alice",
        "\u{0661}.0.0",
    ] {
        assert_eq!(Version::parse(bad), None, "{bad:?}");
    }
    assert_eq!(
        Version::parse(env!("CARGO_PKG_VERSION")),
        Some(Version::current())
    );
}

#[test]
fn a_stamped_version_is_shortened_to_one_the_ingest_takes() {
    for (stamped, short) in [
        ("0.8.0-nightly.20261223.45.gabcdef1", "0.8.0-nightly"),
        ("0.0.0-dispatch.123", "0.0.0"),
        ("0.8.0-rc.1+build.7", "0.8.0-rc"),
        ("0.8.0+build", "0.8.0"),
        ("0.8.0-nightly-alice", "0.8.0"),
    ] {
        let version = Version::parse(stamped).expect(stamped);
        assert_eq!(version.as_str(), short);
        assert!(VERSION_RE.is_match(version.as_str()), "{short}");
        assert_eq!(Version::parse(short), Some(version));
    }
    let nightly = Version::parse("0.8.0-nightly.20261223.45.gabcdef1").unwrap();
    assert_eq!(Channel::of(&nightly), Channel::Nightly);
}

#[test]
fn an_agent_failure_carries_its_kind_class_stage_and_fingerprint() {
    let event = TelemetryEvent::AgentFailed(AgentFailure {
        agent: AgentKind::CodexAcp,
        class: AgentFailureClass::Unavailable,
        stage: AgentStage::Spawn,
    });
    assert_eq!(
        Value::Object(event.properties()),
        json!({
            "agent": "codex-acp",
            "class": "unavailable",
            "stage": "spawn",
            "fingerprint": "codex-acp:unavailable:spawn",
        })
    );
}

#[test]
fn an_agent_kind_names_listed_registry_agents_only() {
    let cases = [
        (Some("acp-registry:claude-acp"), AgentKind::ClaudeAcp),
        (Some("acp-registry:oh-my-pi"), AgentKind::OhMyPi),
        (Some("acp-registry:not-listed"), AgentKind::RegistryOther),
        (Some("acp-registry:custom"), AgentKind::RegistryOther),
        (Some("3f2b9a2e-my-own-agent"), AgentKind::Custom),
        (None, AgentKind::Custom),
    ];
    for (config_id, expected) in cases {
        assert_eq!(
            AgentKind::of_config_id(config_id),
            expected,
            "{config_id:?}"
        );
    }
}

#[test]
fn every_event_emits_exactly_the_keys_its_catalog_row_allows() {
    let samples = samples();
    let names: BTreeSet<_> = samples.iter().map(TelemetryEvent::name).collect();
    let catalog: BTreeSet<_> = CATALOG.iter().map(|spec| spec.name).collect();
    assert_eq!(names, catalog, "every catalog row needs a sample here");
    for spec in CATALOG {
        let emitted: BTreeSet<String> = samples
            .iter()
            .filter(|event| event.name() == spec.name)
            .flat_map(|event| {
                let wire = queued_by("0.8.0", event.clone());
                wire.as_object().unwrap().keys().cloned().collect::<Vec<_>>()
            })
            .collect();
        let allowed: BTreeSet<String> = spec
            .properties
            .iter()
            .map(|(key, _)| (*key).to_string())
            .collect();
        assert_eq!(emitted, allowed, "{}", spec.name);
    }
}

#[test]
fn the_ping_is_anonymous_and_opting_out_is_a_usage_event() {
    assert_eq!(
        TelemetryEvent::DailyPing(DailyPing::current(Surface::Desktop)).tier(),
        Tier::Anonymous
    );
    assert_eq!(TelemetryEvent::TelemetryOptedOut.tier(), Tier::Usage);
}

#[test]
fn a_ping_batch_carries_the_wire_shape_the_ingest_expects() {
    let ping = DailyPing {
        version: Version::current(),
        os: Os::Linux,
        arch: Arch::X86_64,
        channel: Channel::Nightly,
        surface: Surface::Server,
    };
    let install_id = InstallId::mint();
    let at = Utc.with_ymd_and_hms(2026, 12, 20, 9, 30, 0).unwrap();
    let queued = Queued::new(TelemetryEvent::DailyPing(ping.clone()), install_id, at);
    let body: Value = serde_json::from_slice(&batch_body(std::slice::from_ref(&queued))).unwrap();

    assert_eq!(
        body,
        json!({
            "batch": [{
                "event": "daily_ping",
                "uuid": queued.uuid.to_string(),
                "distinct_id": queued.distinct_id.clone(),
                "timestamp": "2026-12-20T09:30:00.000Z",
                "properties": {
                    "version": env!("CARGO_PKG_VERSION"),
                    "os": "linux",
                    "arch": "x86_64",
                    "channel": "nightly",
                    "surface": "server",
                },
            }],
        })
    );
    assert_ne!(
        queued.distinct_id,
        install_id.to_wire(),
        "the ping never carries the install id"
    );
    for id in [queued.uuid.to_string(), queued.distinct_id.clone()] {
        assert_eq!(id, id.to_lowercase(), "ids go out lowercase");
    }
    let again = Queued::new(TelemetryEvent::DailyPing(ping), install_id, at);
    assert_ne!(
        again.distinct_id, queued.distinct_id,
        "each ping gets a fresh distinct_id"
    );
}

#[test]
fn usage_events_are_keyed_by_the_install_id() {
    let install_id = InstallId::mint();
    let queued = Queued::new(TelemetryEvent::TelemetryOptedOut, install_id, Utc::now());
    assert_eq!(queued.distinct_id, install_id.to_wire());
}

#[test]
fn every_event_but_the_ping_and_the_error_events_is_a_usage_event() {
    for spec in CATALOG {
        let expected = match spec.name {
            "daily_ping" => Tier::Anonymous,
            "$exception" | "agent_failed" | "writer_unhealthy" | "update_failed" => Tier::Errors,
            _ => Tier::Usage,
        };
        assert_eq!(spec.tier, expected, "{}", spec.name);
    }
}

#[test]
fn a_chat_names_a_listed_registry_agent_and_nothing_else() {
    let named = |config_id: Option<&str>| {
        TelemetryEvent::ChatStarted {
            agent: AgentKind::of_config_id(config_id),
        }
        .properties()["agent"]
            .clone()
    };
    assert_eq!(named(Some("acp-registry:claude-acp")), "claude-acp");
    assert_eq!(named(Some("acp-registry:not-listed")), "registry_other");
    assert_eq!(named(Some("/home/me/bin/agent --flag")), "custom");
    assert_eq!(named(None), "custom");
}

#[test]
fn the_chat_and_heartbeat_agent_list_is_the_one_closed_list() {
    let listed = catalog_json()["chat_started"]["agent"].clone();
    assert_eq!(listed, json!(AgentKind::VALUES));
    assert!(AgentKind::VALUES.contains(&"custom"));
}

#[test]
fn daily_agent_usage_takes_only_listed_agents_and_models() {
    let row = catalog_json()["agent_usage_daily"].clone();
    assert_eq!(row["agent"], json!(AgentKind::VALUES));
    assert_eq!(row["model"], json!(ModelKind::VALUES));
    assert_eq!(row["tokens_reported"], "boolean");
    assert_eq!(row["turns"], "integer");
    assert!(ModelKind::VALUES.contains(&"custom"));
}

#[test]
fn an_mcp_install_names_only_its_source_never_the_server() {
    assert_eq!(
        catalog_json()["mcp_installed"]["source"],
        json!(["registry", "custom"])
    );
    let source = |from_registry| {
        TelemetryEvent::McpInstalled {
            source: McpSource::of_install(from_registry),
        }
        .properties()
    };
    assert_eq!(Value::Object(source(true)), json!({ "source": "registry" }));
    assert_eq!(Value::Object(source(false)), json!({ "source": "custom" }));
}

#[test]
fn the_agent_list_stays_within_the_worker_string_cap() {
    let every: AgentSet = AgentKind::VALUES
        .iter()
        .filter_map(|wire| AgentKind::from_wire(wire))
        .collect();
    let wire = every.to_wire();
    assert!(wire.len() <= WIRE_STRING_MAX, "{} chars", wire.len());
    assert!(wire.split(',').all(|id| AgentKind::VALUES.contains(&id)));
}

#[test]
fn a_long_agent_list_drops_whole_entries_from_the_end() {
    let ids = ["amp-acp", "antigravity-acp", "auggie"];
    assert_eq!(join_within(ids.into_iter(), 30), "amp-acp,antigravity-acp,auggie");
    assert_eq!(join_within(ids.into_iter(), 29), "amp-acp,antigravity-acp");
    assert_eq!(join_within(ids.into_iter(), 22), "amp-acp");
    assert_eq!(join_within(ids.into_iter(), 6), "");
}

#[test]
fn the_heartbeat_joins_agents_and_omits_an_unknown_rss() {
    let agents: AgentSet = [AgentKind::CodexAcp, AgentKind::Custom, AgentKind::ClaudeAcp]
        .into_iter()
        .collect();
    let props = TelemetryEvent::Heartbeat(Heartbeat {
        terminals: 2,
        subagents: 1,
        chats: 3,
        agents,
        idle_rss_mb: None,
    })
    .properties();
    assert_eq!(
        Value::Object(props),
        json!({
            "terminals_7d": 2,
            "subagents_7d": 1,
            "chats_7d": 3,
            "agents_used": "claude-acp,codex-acp,custom",
        })
    );
}

#[test]
fn an_owner_hash_is_exactly_64_lowercase_hex_characters() {
    assert_eq!(
        OwnerHash::parse(OWNER_HASH).map(|hash| hash.as_str().to_string()),
        Some(OWNER_HASH.to_string())
    );
    let bad = [
        String::new(),
        "72639723".to_string(),
        "me@example.com".to_string(),
        OWNER_HASH[1..].to_string(),
        format!("{OWNER_HASH}0"),
        OWNER_HASH.to_uppercase(),
        format!("{}g", &OWNER_HASH[1..]),
    ];
    for raw in bad {
        assert_eq!(OwnerHash::parse(&raw), None, "{raw:?}");
    }
}

#[test]
fn the_owner_event_is_a_usage_event_keyed_by_the_install_id_with_only_the_hash() {
    let install_id = InstallId::mint();
    let at = Utc.with_ymd_and_hms(2026, 12, 22, 4, 0, 0).unwrap();
    let event = TelemetryEvent::InstallOwnerObserved(OwnerHash::parse(OWNER_HASH).unwrap());
    assert_eq!(event.tier(), Tier::Usage);
    let queued = Queued::new(event, install_id, at);
    let body: Value = serde_json::from_slice(&batch_body(std::slice::from_ref(&queued))).unwrap();
    assert_eq!(
        body,
        json!({
            "batch": [{
                "event": "install_owner_observed",
                "uuid": queued.uuid.to_string(),
                "distinct_id": install_id.to_wire(),
                "timestamp": "2026-12-22T04:00:00.000Z",
                "properties": { "owner_hash": OWNER_HASH },
            }],
        })
    );
}

#[test]
fn an_onboarding_step_is_a_usage_event_with_its_step_and_outcome() {
    let event = TelemetryEvent::OnboardingStep {
        step: OnboardingStep::Agents,
        outcome: StepOutcome::Skipped,
    };
    assert_eq!(event.tier(), Tier::Usage);
    assert_eq!(
        Value::Object(event.properties()),
        json!({ "step": "agents", "outcome": "skipped" })
    );
}

#[test]
fn onboarding_step_names_parse_from_their_wire_values_only() {
    for wire in OnboardingStep::VALUES {
        let step: OnboardingStep = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(step.as_str(), *wire);
    }
    for wire in StepOutcome::VALUES {
        let outcome: StepOutcome = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(outcome.as_str(), *wire);
    }
    assert!(serde_json::from_value::<OnboardingStep>(json!("/home/me/project")).is_err());
    assert!(serde_json::from_value::<StepOutcome>(json!("Completed")).is_err());
}

#[test]
fn a_client_report_becomes_one_onboarding_step_and_refuses_extra_fields() {
    let report: super::OnboardingStepReport =
        serde_json::from_value(json!({ "step": "project", "outcome": "completed" })).unwrap();
    assert_eq!(
        report.event(),
        TelemetryEvent::OnboardingStep {
            step: OnboardingStep::Project,
            outcome: StepOutcome::Completed,
        }
    );
    assert!(serde_json::from_value::<super::OnboardingStepReport>(json!({
        "step": "project",
        "outcome": "completed",
        "path": "/home/me/project",
    }))
    .is_err());
}
