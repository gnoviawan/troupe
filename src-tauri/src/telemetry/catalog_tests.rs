use std::collections::BTreeSet;
use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use serde_json::{json, Value};

use super::catalog::{
    catalog_json, event_docs_json, join_within, AgentFailure, AgentFailureClass, AgentKind,
    AgentSet, AgentStage, Arch, Channel, DailyPing, ExceptionReport, Heartbeat, McpSource, Os,
    Surface, TelemetryEvent, Tier, UpdateStage, Version, WriterFailure, CATALOG, WIRE_STRING_MAX,
};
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
        ]),
        json!({
            "daily_ping": { "tier": "Anonymous ping", "sent_when": "Once per day (UTC)" },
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
        })
    );
}

#[test]
fn the_catalog_lists_the_ping_with_exactly_its_five_properties() {
    let catalog = catalog_json();
    assert_eq!(
        json!({
            "daily_ping": catalog["daily_ping"],
            "telemetry_opted_out": catalog["telemetry_opted_out"],
        }),
        json!({
            "daily_ping": {
                "arch": ["x86_64", "aarch64", "other"],
                "channel": ["stable", "nightly"],
                "os": ["macos", "windows", "linux", "other"],
                "surface": ["desktop", "server"],
                "version": "semver",
            },
            "telemetry_opted_out": {},
        })
    );
}

fn samples() -> Vec<TelemetryEvent> {
    vec![
        TelemetryEvent::DailyPing(DailyPing::current(Surface::Server)),
        TelemetryEvent::TelemetryOptedOut,
        TelemetryEvent::Exception(ExceptionReport::panic("boom", "src/lib.rs:1:1", "")),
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
            surface: Surface::Server,
        },
        TelemetryEvent::AppStarted { startup_ms: 420 },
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
        json!({ "$exception_list": "exception_list" })
    );
    assert_eq!(catalog["agent_failed"]["fingerprint"], json!("string"));
    assert_eq!(
        catalog["agent_failed"]["stage"],
        json!(["spawn", "initialize", "session_new", "running"])
    );
    assert_eq!(
        catalog["writer_unhealthy"],
        json!({ "reason": ["disk_full", "io", "other"] })
    );
    assert_eq!(
        catalog["update_failed"],
        json!({
            "stage": ["check", "download", "install"],
            "surface": ["desktop", "server"],
        })
    );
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
    for event in samples {
        let emitted: BTreeSet<String> = event.properties().keys().cloned().collect();
        let allowed: BTreeSet<String> = event
            .spec()
            .properties
            .iter()
            .map(|(key, _)| (*key).to_string())
            .collect();
        assert_eq!(emitted, allowed, "{}", event.name());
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
    let queued = Queued::new(TelemetryEvent::DailyPing(ping), install_id, at);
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
