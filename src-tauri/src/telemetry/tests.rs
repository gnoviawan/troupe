use std::path::Path;

use chrono::{TimeZone, Utc};

use super::catalog::{Surface, TelemetryEvent};
use super::policy::{DisabledBy, EnvSwitches, OffSwitch};
use super::state::{self, Choice};
use super::{utc_day, ConsentChange, Telemetry, TelemetryView};

fn open_without_off_switch(dir: &Path) -> Telemetry {
    let telemetry = Telemetry::open(dir.to_path_buf(), Surface::Server, false);
    *telemetry.env.lock() = EnvSwitches::default();
    telemetry
}

fn queued_names(telemetry: &Telemetry) -> Vec<&'static str> {
    telemetry
        .pending
        .lock()
        .queue
        .iter()
        .map(|queued| queued.event.name())
        .collect()
}

#[test]
fn a_consent_change_is_persisted_and_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let view = telemetry
        .update(&ConsentChange {
            usage: Some(Choice::Granted),
            errors: Some(Choice::Granted),
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
    let noticed_at = view.noticed_at_ms.expect("notice recorded");

    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state::state_path(dir.path())).unwrap())
            .unwrap();
    assert_eq!(on_disk["usage"], "granted");
    assert_eq!(on_disk["errors"], "granted");
    assert_eq!(on_disk["noticed_at_ms"], noticed_at);

    let restarted = open_without_off_switch(dir.path());
    assert_eq!(
        restarted.view(),
        TelemetryView {
            anonymous: true,
            usage: Choice::Granted,
            errors: Choice::Granted,
            noticed_at_ms: Some(noticed_at),
            disabled_by: None,
            disabled_by_var: None,
        }
    );
}

#[test]
fn a_second_notice_keeps_the_first_timestamp() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let noticed = ConsentChange {
        noticed: Some(true),
        ..ConsentChange::default()
    };
    let first = telemetry.update(&noticed).unwrap().noticed_at_ms;
    let second = telemetry.update(&noticed).unwrap().noticed_at_ms;
    assert_eq!(first, second);
}

#[test]
fn turning_usage_off_sends_one_final_opt_out_then_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry
        .update(&ConsentChange {
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
    let deny = ConsentChange {
        usage: Some(Choice::Denied),
        ..ConsentChange::default()
    };

    telemetry.update(&deny).unwrap();
    telemetry.update(&deny).unwrap();
    telemetry.record(TelemetryEvent::TelemetryOptedOut);

    assert_eq!(queued_names(&telemetry), vec!["telemetry_opted_out"]);
}

#[test]
fn turning_usage_off_before_the_notice_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry
        .update(&ConsentChange {
            usage: Some(Choice::Denied),
            ..ConsentChange::default()
        })
        .unwrap();
    assert!(queued_names(&telemetry).is_empty());
}

#[test]
fn turning_the_ping_off_drops_a_queued_ping() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry.queue_daily_ping(Utc::now());
    assert_eq!(queued_names(&telemetry), vec!["daily_ping"]);

    telemetry
        .update(&ConsentChange {
            anonymous: Some(false),
            ..ConsentChange::default()
        })
        .unwrap();
    telemetry.queue_daily_ping(Utc::now());

    assert!(queued_names(&telemetry).is_empty());
}

#[test]
fn the_daily_ping_is_queued_once_and_not_again_after_it_was_sent_today() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry.queue_daily_ping(Utc::now());
    telemetry.queue_daily_ping(Utc::now());
    let batch = std::mem::take(&mut telemetry.pending.lock().queue);
    assert_eq!(batch.len(), 1);

    telemetry.mark_pinged(&batch);
    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_ping(Utc::now());

    assert_eq!(
        restarted.state.lock().last_ping_day,
        Some(utc_day(Utc::now()))
    );
    assert!(queued_names(&restarted).is_empty());
}

#[test]
fn an_unsent_ping_is_queued_again_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    open_without_off_switch(dir.path()).queue_daily_ping(Utc::now());
    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_ping(Utc::now());
    assert_eq!(queued_names(&restarted), vec!["daily_ping"]);
}

#[test]
fn an_off_switch_blocks_recording_and_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    *telemetry.env.lock() = EnvSwitches {
        off: Some(OffSwitch::Ci("CI")),
    };
    telemetry.queue_daily_ping(Utc::now());
    assert!(queued_names(&telemetry).is_empty());
    assert_eq!(telemetry.view().disabled_by, Some(DisabledBy::Ci));
    assert_eq!(telemetry.view().disabled_by_var.as_deref(), Some("CI"));
}

#[test]
fn unknown_consent_fields_are_refused() {
    let parsed: Result<ConsentChange, _> =
        serde_json::from_str(r#"{"usage":"granted","path":"/x"}"#);
    assert!(parsed.is_err());
    let parsed: ConsentChange =
        serde_json::from_str(r#"{"usage":"denied","noticed":true}"#).unwrap();
    assert_eq!(
        parsed,
        ConsentChange {
            usage: Some(Choice::Denied),
            noticed: Some(true),
            ..ConsentChange::default()
        }
    );
}

#[test]
fn spooled_events_follow_the_consent_in_force_but_the_opt_out_always_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    assert!(telemetry.spooled_event_allowed("daily_ping"));

    telemetry
        .update(&ConsentChange {
            anonymous: Some(false),
            usage: Some(Choice::Denied),
            ..ConsentChange::default()
        })
        .unwrap();

    assert!(!telemetry.spooled_event_allowed("daily_ping"));
    assert!(telemetry.spooled_event_allowed("telemetry_opted_out"));
    assert!(!telemetry.spooled_event_allowed("an_event_no_catalog_lists"));
}

#[test]
fn turning_the_ping_off_and_on_again_queues_the_dropped_ping() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry.queue_daily_ping(Utc::now());
    for anonymous in [false, true] {
        telemetry
            .update(&ConsentChange {
                anonymous: Some(anonymous),
                ..ConsentChange::default()
            })
            .unwrap();
    }
    telemetry.queue_daily_ping(Utc::now());
    assert_eq!(queued_names(&telemetry), vec!["daily_ping"]);
}

#[test]
fn a_long_running_host_pings_at_start_and_spreads_the_next_day_over_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let noon = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
    let midnight = Utc.with_ymd_and_hms(2026, 12, 21, 0, 0, 0).unwrap();
    let first = open_without_off_switch(dir.path());
    first.queue_daily_ping(noon);
    let batch = std::mem::take(&mut first.pending.lock().queue);
    assert_eq!(batch.len(), 1, "the first check in a process pings at once");
    first.mark_pinged(&batch);

    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_ping(noon + chrono::Duration::hours(3));
    assert!(queued_names(&restarted).is_empty(), "already pinged today");
    restarted.queue_daily_ping(midnight);
    assert!(queued_names(&restarted).is_empty(), "waits past 00:00 UTC");
    restarted.queue_daily_ping(midnight + chrono::Duration::minutes(60));
    assert_eq!(queued_names(&restarted), vec!["daily_ping"]);
}

fn an_exception() -> TelemetryEvent {
    TelemetryEvent::Exception(super::exception::ExceptionReport::panic(
        "boom",
        "src/lib.rs:1:1",
        "",
    ))
}

#[test]
fn error_reports_are_recorded_only_after_they_are_granted() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry.record(an_exception());
    assert!(
        queued_names(&telemetry).is_empty(),
        "undecided records nothing"
    );

    telemetry
        .update(&ConsentChange {
            errors: Some(Choice::Granted),
            ..ConsentChange::default()
        })
        .unwrap();
    telemetry.record(an_exception());
    assert_eq!(queued_names(&telemetry), vec!["$exception"]);

    telemetry
        .update(&ConsentChange {
            errors: Some(Choice::Denied),
            ..ConsentChange::default()
        })
        .unwrap();
    assert!(
        queued_names(&telemetry).is_empty(),
        "denying drops queued reports"
    );
}

#[test]
fn only_uncaught_and_error_boundary_errors_are_sent_from_the_renderer() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    grant_errors(&telemetry);
    let error = |source| super::exception::FrontendError {
        source,
        error_type: None,
        message: "paste move failed for plan.docx",
        frames: &[],
    };

    assert!(!telemetry.record_frontend(&error(Some("file-explorer"))));
    assert!(!telemetry.record_frontend(&error(None)));
    assert!(queued_names(&telemetry).is_empty(), "a log line stays local");

    assert!(telemetry.record_frontend(&error(Some("window.onerror"))));
    assert!(telemetry.record_frontend(&error(Some("ErrorBoundary:Terminal Pane"))));
    assert_eq!(queued_names(&telemetry), vec!["$exception", "$exception"]);
}

#[test]
fn the_limiter_caps_each_error_event_per_minute() {
    let mut limiter = super::sender::Limiter::default();
    let spec = an_exception().spec();
    let admitted = (0..40).filter(|_| limiter.admit(spec, 120)).count();
    assert_eq!(admitted, super::sender::PER_NAME_PER_MINUTE as usize);
    assert!(limiter.admit(spec, 180), "a new minute admits again");
}

fn a_panic() -> super::crash::Panic {
    super::crash::Panic {
        thread: "main".into(),
        location: "src/app.rs:1:1".into(),
        message: "boom".into(),
        backtrace: String::new(),
    }
}

fn crash_files(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("spool")).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| super::crash::is_crash_file(&entry.path()))
            .count()
    })
}

fn grant_errors(telemetry: &Telemetry) {
    telemetry
        .update(&ConsentChange {
            errors: Some(Choice::Granted),
            ..ConsentChange::default()
        })
        .unwrap();
}

#[test]
fn a_panic_writes_a_crash_record_only_while_error_reports_are_granted() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    super::crash::record(&telemetry, &a_panic());
    assert_eq!(crash_files(dir.path()), 0, "undecided");

    grant_errors(&telemetry);
    super::crash::record(&telemetry, &a_panic());
    assert_eq!(crash_files(dir.path()), 1, "granted");

    *telemetry.env.lock() = EnvSwitches {
        off: Some(OffSwitch::DoNotTrack),
    };
    super::crash::record(&telemetry, &a_panic());
    assert_eq!(crash_files(dir.path()), 1, "off switch set");
}

#[test]
fn a_panic_reaches_the_local_log_before_its_crash_record_is_built() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    grant_errors(&telemetry);
    let mut files_when_logged = None;
    super::crash::log_then_record(&a_panic(), Some(&telemetry), |_| {
        files_when_logged = Some(crash_files(dir.path()));
    });
    assert_eq!(files_when_logged, Some(0));
    assert_eq!(crash_files(dir.path()), 1);
}

#[test]
fn a_panic_while_the_state_lock_is_held_writes_no_crash_record() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    grant_errors(&telemetry);
    let held = telemetry.state.lock();
    super::crash::record(&telemetry, &a_panic());
    drop(held);
    assert_eq!(crash_files(dir.path()), 0);
}

#[test]
fn turning_error_reports_off_deletes_saved_crashes() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let errors = |choice| ConsentChange {
        errors: Some(choice),
        ..ConsentChange::default()
    };
    telemetry.update(&errors(Choice::Granted)).unwrap();
    let saved = super::crash::write(
        &dir.path().join("spool"),
        &super::crash::CrashRecord {
            captured_at_ms: Utc::now().timestamp_millis(),
            event: serde_json::json!({ "event": "$exception" }),
        },
    )
    .unwrap();

    telemetry.update(&errors(Choice::Denied)).unwrap();

    assert!(!saved.exists());
}
