use std::collections::BTreeSet;
use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use serde_json::{json, Value};

use super::catalog::{
    catalog_json, event_docs_json, AgentFailure, AgentFailureClass, AgentKind, AgentStage, Arch,
    Channel, DailyPing, ExceptionReport, Os, Surface, TelemetryEvent, Tier, UpdateStage, Version,
    WriterFailure, CATALOG,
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
    assert_eq!(
        event_docs_json(),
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
    ]
}

#[test]
fn the_error_events_are_error_reports_keyed_by_the_install_id() {
    let install_id = InstallId::mint();
    for event in samples().into_iter().skip(2) {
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
