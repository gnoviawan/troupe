use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use uuid::Uuid;

use super::catalog::{Os, TelemetryEvent};
use super::client::{ChatsOpenedReport, ClientKind, Occurrence, MAX_CHAT_OPENS};
use super::exception::FrontendError;
use super::program::ClientBuild;
use super::state::{self, Choice};
use super::tests::{noticed, open_without_off_switch, queued_names, queued_properties};
use super::{ConsentChange, Telemetry};

fn errors(choice: Choice) -> ConsentChange {
    ConsentChange {
        errors: Some(choice),
        ..ConsentChange::default()
    }
}

fn rune_panic() -> FrontendError<'static> {
    FrontendError {
        client: Some(ClientKind::RuneDesktop),
        source: Some("rune.panic"),
        message: "boom",
        location: Some("apps/rune/crates/app/src/chat.rs:1:1"),
        ..FrontendError::default()
    }
}

fn at(at: DateTime<Utc>) -> Option<Occurrence> {
    Some(Occurrence {
        id: Uuid::new_v4(),
        at,
    })
}

/// Error reports have been on for `granted`.
fn granted_for(dir: &Path, granted: Duration) -> Telemetry {
    let telemetry = open_without_off_switch(dir);
    telemetry.update(&errors(Choice::Granted)).unwrap();
    let since = (Utc::now() - granted).timestamp_millis();
    telemetry.state.lock().errors_granted_at_ms = Some(since);
    telemetry
}

#[test]
fn a_crash_from_before_error_reports_were_turned_on_is_never_sent() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::hours(1));

    assert!(!telemetry.record_frontend(&rune_panic(), at(Utc::now() - Duration::hours(2))));
    assert!(telemetry.record_frontend(&rune_panic(), at(Utc::now() - Duration::minutes(30))));
    assert_eq!(queued_names(&telemetry), vec!["$exception"]);
}

#[test]
fn turning_error_reports_off_and_on_again_leaves_out_the_crashes_in_between() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::hours(1));
    telemetry.update(&errors(Choice::Denied)).unwrap();
    telemetry.update(&errors(Choice::Granted)).unwrap();

    assert!(!telemetry.record_frontend(&rune_panic(), at(Utc::now() - Duration::minutes(30))));
}

#[test]
fn a_reset_install_id_leaves_out_the_crashes_from_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::hours(1));
    telemetry
        .update(&ConsentChange {
            reset_install_id: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();

    assert!(!telemetry.record_frontend(&rune_panic(), at(Utc::now() - Duration::minutes(30))));
    assert!(telemetry.record_frontend(&rune_panic(), at(Utc::now())));
}

#[test]
fn a_grant_from_an_older_build_is_dated_once_when_the_host_starts() {
    let dir = tempfile::tempdir().unwrap();
    open_without_off_switch(dir.path())
        .update(&errors(Choice::Granted))
        .unwrap();
    let path = state::state_path(dir.path());
    let mut on_disk: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    on_disk
        .as_object_mut()
        .unwrap()
        .remove("errors_granted_at_ms");
    std::fs::write(&path, on_disk.to_string()).unwrap();

    let dated = |telemetry: Telemetry| telemetry.state.lock().errors_granted_at_ms;
    let first = dated(open_without_off_switch(dir.path()));
    let second = dated(open_without_off_switch(dir.path()));

    assert!(first.is_some());
    assert_eq!(second, first);
}

#[test]
fn a_crash_that_arrives_twice_is_queued_once_with_the_id_and_time_it_happened() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::hours(1));
    let crash = at(Utc::now() - Duration::minutes(5));

    assert!(telemetry.record_frontend(&rune_panic(), crash));
    assert!(!telemetry.record_frontend(&rune_panic(), crash));

    let pending = telemetry.pending.lock();
    let sent: Vec<_> = pending
        .queue
        .iter()
        .map(|queued| Occurrence {
            id: queued.uuid,
            at: queued.timestamp,
        })
        .collect();
    assert_eq!(sent, vec![crash.unwrap()]);
}

#[test]
fn a_panic_needs_its_age_and_one_older_than_a_week_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::days(30));

    assert!(!telemetry.record_frontend(&rune_panic(), None));
    assert!(!telemetry.record_frontend(&rune_panic(), at(Utc::now() - Duration::days(8))));
    assert!(telemetry.record_frontend(&rune_panic(), at(Utc::now() - Duration::days(6))));
}

#[test]
fn a_report_from_a_clock_that_was_set_back_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::hours(1));
    let aged = |age| Occurrence::parse(Some(&Uuid::new_v4().to_string()), Some(age), Utc::now());
    let uncaught = FrontendError {
        client: Some(ClientKind::RuneWeb),
        source: Some("window.onerror"),
        message: "boom",
        ..FrontendError::default()
    };

    assert!(!telemetry.record_frontend(&rune_panic(), aged(-3_600_000.0)));
    assert!(!telemetry.record_frontend(&uncaught, aged(-3_600_000.0)));
    assert!(telemetry.record_frontend(&rune_panic(), aged(-20.0)));
}

#[test]
fn an_occurrence_needs_a_uuid_and_an_age_in_range() {
    let now = Utc::now();
    let id = "8f3b2a1c-0d9e-4f7a-8b5c-4d3e2f1a0b9c";
    let parse = |id, age| Occurrence::parse(id, age, now).map(|occurrence| occurrence.at);

    assert_eq!(
        parse(Some(id), Some(1500.0)),
        Some(now - Duration::milliseconds(1500))
    );
    assert_eq!(parse(Some(id), Some(-5.0)), Some(now), "a clock set back");
    assert_eq!(parse(Some(id), Some(f64::MAX)), None);
    assert_eq!(parse(Some(id), None), None);
    assert_eq!(parse(Some("crash-1"), Some(0.0)), None);
    assert_eq!(parse(None, Some(0.0)), None);
}

fn report(body: serde_json::Value) -> serde_json::Result<ChatsOpenedReport> {
    serde_json::from_value(body)
}

#[test]
fn chat_open_times_become_events_in_steps_of_50_ms() {
    let latencies = [0.0, 24.9, 25.0, 137.4, 1_024.0, 9e9, -3.0];
    let report = report(json!({ "client": "rune-web", "latencies_ms": latencies })).unwrap();

    let events: Vec<_> = report
        .events()
        .map(|event| serde_json::Value::Object(event.properties()))
        .collect();

    let expected: Vec<_> = [0, 0, 50, 150, 1_000, 60_000, 0]
        .map(|ms| json!({ "latency_ms": ms, "client": "rune-web" }))
        .to_vec();
    assert_eq!(events, expected);
}

#[test]
fn a_report_of_chat_open_times_names_a_known_client_and_nothing_else() {
    for client in ClientKind::VALUES {
        assert!(report(json!({ "client": client, "latencies_ms": [] })).is_ok());
    }
    assert!(report(json!({ "client": "/home/me", "latencies_ms": [] })).is_err());
    assert!(report(json!({ "client": "rune-web", "latencies_ms": [], "chat": "x" })).is_err());

    let many = vec![10.0; MAX_CHAT_OPENS + 10];
    let many = report(json!({ "client": "rune-web", "latencies_ms": many })).unwrap();
    assert_eq!(many.events().count(), MAX_CHAT_OPENS);
}

#[test]
fn chat_open_times_name_the_app_that_measured_them() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    for body in [
        json!({ "client": "rune-desktop", "latencies_ms": [100.0], "version": "0.0.9", "os": "macos" }),
        json!({ "client": "rune-web", "latencies_ms": [100.0], "page_age_ms": null }),
        json!({ "client": "react-desktop", "latencies_ms": [100.0] }),
    ] {
        telemetry.record_chats_opened(&report(body).unwrap());
    }

    assert_eq!(
        queued_properties(&telemetry),
        [
            json!({
                "client": "rune-desktop", "latency_ms": 100,
                "version": "0.0.9", "os": "macos", "surface": "desktop",
            }),
            json!({ "client": "rune-web", "latency_ms": 100 }),
            json!({
                "client": "react-desktop", "latency_ms": 100,
                "version": env!("CARGO_PKG_VERSION"),
                "os": Os::current().as_str(),
                "surface": "server",
            }),
        ]
    );
}

#[test]
fn chat_open_times_of_a_page_that_this_run_served_name_the_host() {
    super::mark_process_start();
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    let page = json!({ "client": "react-web", "latencies_ms": [100.0], "page_age_ms": 0.0 });
    telemetry.record_chats_opened(&report(page).unwrap());

    assert_eq!(
        queued_properties(&telemetry),
        [json!({
            "client": "react-web", "latency_ms": 100,
            "version": env!("CARGO_PKG_VERSION"), "surface": "server",
        })]
    );
}

#[test]
fn a_rune_desktop_crash_names_the_version_from_its_crash_file_or_none() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::hours(1));
    for version in [Some("0.0.9"), Some("unknown build"), None] {
        let crash = FrontendError {
            build: ClientBuild {
                version,
                os: Some("windows"),
                ..ClientBuild::default()
            },
            ..rune_panic()
        };
        assert!(telemetry.record_frontend(&crash, at(Utc::now())));
    }

    let sent = queued_properties(&telemetry);
    let versions: Vec<_> = sent.iter().map(|props| props.get("version")).collect();
    assert_eq!(versions, [Some(&json!("0.0.9")), None, None]);
    for props in &sent {
        assert_eq!(props["os"], "windows");
        assert_eq!(props["surface"], "desktop");
        assert_eq!(props["$exception_list"], sent[0]["$exception_list"]);
    }
}

#[test]
fn chat_open_times_wait_for_the_notice() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let opened = TelemetryEvent::ChatOpened {
        latency_ms: 150,
        client: ClientKind::ReactDesktop,
    };
    assert!(!telemetry.record(opened.clone()));

    telemetry
        .update(&ConsentChange {
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
    assert!(telemetry.record(opened));
}
