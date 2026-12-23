use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use uuid::Uuid;

use super::client::{ClientKind, Occurrence};
use super::exception::FrontendError;
use super::program::ClientBuild;
use super::state::{self, Choice};
use super::tests::{open_without_off_switch, queued_names, queued_properties};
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

#[tokio::test]
async fn an_error_does_not_wait_for_the_next_batch() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = granted_for(dir.path(), Duration::hours(1));
    let woken = || async {
        let wait = std::time::Duration::from_millis(50);
        tokio::time::timeout(wait, telemetry.wake.notified())
            .await
            .is_ok()
    };
    let uncaught = FrontendError {
        client: Some(ClientKind::RuneWeb),
        source: Some("window.onerror"),
        message: "boom",
        ..FrontendError::default()
    };
    woken().await;

    assert!(!woken().await);
    assert!(telemetry.record_frontend(&rune_panic(), at(Utc::now())));
    assert!(woken().await, "a crash that a client handed over");
    assert!(telemetry.record_frontend(&uncaught, None));
    assert!(woken().await, "an error in a page");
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
