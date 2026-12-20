use std::collections::BTreeSet;
use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use serde_json::{json, Value};

use super::catalog::{
    catalog_json, event_docs_json, Arch, Channel, DailyPing, Os, Surface, TelemetryEvent, Tier,
    Version, CATALOG, NO_PERSON_PROFILE,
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
                "sent_when": "Once, when you turn usage stats off",
            },
        })
    );
}

#[test]
fn the_catalog_lists_the_ping_with_exactly_its_five_properties() {
    assert_eq!(
        catalog_json(),
        json!({
            "daily_ping": {
                "$process_person_profile": "boolean",
                "arch": ["x86_64", "aarch64", "other"],
                "channel": ["stable", "nightly"],
                "os": ["macos", "windows", "linux", "other"],
                "surface": ["desktop", "server"],
                "version": "semver",
            },
            "telemetry_opted_out": {
                "$process_person_profile": "boolean",
            },
        })
    );
}

fn samples() -> Vec<TelemetryEvent> {
    vec![
        TelemetryEvent::DailyPing(DailyPing::current(Surface::Server)),
        TelemetryEvent::TelemetryOptedOut,
    ]
}

#[test]
fn every_event_emits_exactly_the_keys_its_catalog_row_allows() {
    let samples = samples();
    let names: BTreeSet<_> = samples.iter().map(TelemetryEvent::name).collect();
    let catalog: BTreeSet<_> = CATALOG.iter().map(|spec| spec.name).collect();
    assert_eq!(names, catalog, "every catalog row needs a sample here");
    for event in samples {
        let emitted: BTreeSet<String> = event.properties().keys().cloned().collect();
        let mut allowed: BTreeSet<String> = event
            .spec()
            .properties
            .iter()
            .map(|(key, _)| (*key).to_string())
            .collect();
        allowed.insert(NO_PERSON_PROFILE.to_string());
        assert_eq!(emitted, allowed, "{}", event.name());
        assert_eq!(event.properties()[NO_PERSON_PROFILE], Value::Bool(false));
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
                    "$process_person_profile": false,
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
