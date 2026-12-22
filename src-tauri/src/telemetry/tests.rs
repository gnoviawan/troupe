use std::path::Path;
use std::time::Duration;

use chrono::{TimeZone, Utc};

use super::catalog::{
    AcquisitionSource, AgentFailure, AgentFailureClass, AgentKind, AgentStage, Os, OwnerHash,
    Surface, TelemetryEvent, UpdateStage, Version, WriterFailure,
};
use super::heartbeat::{self, Tick};
use super::policy::{DisabledBy, EnvSwitches, OffSwitch};
use super::state::{self, Choice};
use super::{utc_day, ConsentChange, Telemetry, TelemetryView};

fn open_beside(dir: &Path, sessions_dir: &Path) -> Telemetry {
    let telemetry = Telemetry::open(
        dir.to_path_buf(),
        || super::has_saved_chats(sessions_dir),
        Surface::Server,
        false,
    );
    *telemetry.env.lock() = EnvSwitches::default();
    telemetry
}

pub(crate) fn open_without_off_switch(dir: &Path) -> Telemetry {
    open_beside(dir, &dir.join("no-saved-chats"))
}

/// The properties of each queued event, as they go out.
pub(crate) fn queued_properties(telemetry: &Telemetry) -> Vec<serde_json::Value> {
    telemetry
        .pending
        .lock()
        .queue
        .iter()
        .map(|queued| queued.to_wire()["properties"].clone())
        .collect()
}

pub(crate) fn queued_names(telemetry: &Telemetry) -> Vec<&'static str> {
    telemetry
        .pending
        .lock()
        .queue
        .iter()
        .map(|queued| queued.event.name())
        .collect()
}

/// Whether the sender was told to send now instead of at its next interval.
pub(crate) async fn sender_woken(telemetry: &Telemetry) -> bool {
    tokio::time::timeout(Duration::from_millis(50), telemetry.wake.notified())
        .await
        .is_ok()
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
            install_id: view.install_id.clone(),
            anonymous: true,
            usage: Choice::Granted,
            errors: Choice::Granted,
            noticed_at_ms: Some(noticed_at),
            consent_count: 1,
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

    telemetry.mark_sent(&batch);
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

fn onboarding_answers(usage: Choice) -> ConsentChange {
    ConsentChange {
        noticed: Some(true),
        usage: Some(usage),
        heard_from: Some(AcquisitionSource::Youtube),
        ..ConsentChange::default()
    }
}

#[test]
fn the_onboarding_answer_is_sent_with_usage_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry
        .update(&onboarding_answers(Choice::Granted))
        .unwrap();

    let queue = telemetry.pending.lock().queue.clone();
    assert_eq!(queue.len(), 1);
    assert_eq!(
        queue[0].event,
        TelemetryEvent::AcquisitionAnswered(AcquisitionSource::Youtube)
    );
    assert_eq!(
        serde_json::Value::Object(queue[0].event.properties()),
        serde_json::json!({ "source": "youtube" })
    );
}

#[tokio::test]
async fn the_onboarding_answer_wakes_the_sender_instead_of_waiting_for_the_next_interval() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry
        .update(&onboarding_answers(Choice::Granted))
        .unwrap();
    assert!(sender_woken(&telemetry).await);
}

#[test]
fn the_onboarding_answer_is_dropped_with_usage_denied() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry
        .update(&onboarding_answers(Choice::Denied))
        .unwrap();
    assert!(queued_names(&telemetry).is_empty());
}

#[test]
fn the_onboarding_answer_is_dropped_by_an_off_switch() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    *telemetry.env.lock() = EnvSwitches {
        off: Some(OffSwitch::DoNotTrack),
    };
    telemetry
        .update(&onboarding_answers(Choice::Granted))
        .unwrap();
    assert!(queued_names(&telemetry).is_empty());
}

#[test]
fn the_onboarding_answer_is_sent_once_even_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    for usage in [Choice::Denied, Choice::Granted, Choice::Granted] {
        telemetry.update(&onboarding_answers(usage)).unwrap();
    }
    assert_eq!(queued_names(&telemetry), vec!["acquisition_answered"]);
    let batch = std::mem::take(&mut telemetry.pending.lock().queue);
    telemetry.mark_sent(&batch);

    let restarted = open_without_off_switch(dir.path());
    restarted
        .update(&onboarding_answers(Choice::Granted))
        .unwrap();
    assert!(queued_names(&restarted).is_empty());
}

#[test]
fn the_onboarding_answer_waits_when_its_grant_is_older_than_a_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let acted_on = telemetry.view().consent_count;
    let refused = telemetry
        .update(&onboarding_answers(Choice::Denied))
        .unwrap();
    let grant = |consent_count| ConsentChange {
        consent_count: Some(consent_count),
        ..onboarding_answers(Choice::Granted)
    };

    telemetry.update(&grant(acted_on)).unwrap();
    assert!(!queued_names(&telemetry).contains(&"acquisition_answered"));

    telemetry.update(&grant(refused.consent_count)).unwrap();
    assert!(queued_names(&telemetry).contains(&"acquisition_answered"));
}

#[test]
fn the_onboarding_answer_is_not_stored() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry
        .update(&onboarding_answers(Choice::Granted))
        .unwrap();
    let on_disk = std::fs::read_to_string(state::state_path(dir.path())).unwrap();
    assert!(!on_disk.contains("youtube"), "{on_disk}");
}

#[test]
fn spooled_events_follow_the_consent_in_force_but_the_opt_out_always_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    assert!(may_leave(&telemetry, "daily_ping"));

    telemetry
        .update(&ConsentChange {
            anonymous: Some(false),
            usage: Some(Choice::Denied),
            ..ConsentChange::default()
        })
        .unwrap();

    assert!(!may_leave(&telemetry, "daily_ping"));
    assert!(may_leave(&telemetry, "telemetry_opted_out"));
    assert!(!may_leave(&telemetry, "an_event_no_catalog_lists"));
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
    first.mark_sent(&batch);

    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_ping(noon + chrono::Duration::hours(3));
    assert!(queued_names(&restarted).is_empty(), "already pinged today");
    restarted.queue_daily_ping(midnight);
    assert!(queued_names(&restarted).is_empty(), "waits past 00:00 UTC");
    restarted.queue_daily_ping(midnight + chrono::Duration::minutes(60));
    assert_eq!(queued_names(&restarted), vec!["daily_ping"]);
}

fn may_leave(telemetry: &Telemetry, name: &str) -> bool {
    telemetry.may_leave_now(name, &telemetry.view().install_id)
}

fn an_exception() -> TelemetryEvent {
    TelemetryEvent::Exception(super::exception::ExceptionReport::panic(
        "boom",
        "src/lib.rs:1:1",
        "",
        None,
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
        ..super::exception::FrontendError::default()
    };

    assert!(!telemetry.record_frontend(&error(Some("file-explorer")), None));
    assert!(!telemetry.record_frontend(&error(None), None));
    assert!(queued_names(&telemetry).is_empty(), "a log line stays local");

    assert!(telemetry.record_frontend(&error(Some("window.onerror")), None));
    assert!(telemetry.record_frontend(&error(Some("ErrorBoundary:Terminal Pane")), None));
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

#[test]
fn an_event_sent_often_leaves_room_for_error_reports() {
    let mut limiter = super::sender::Limiter::default();
    let chat = chat_opened().spec();
    let minutes = u64::from(super::sender::PER_NAME_PER_RUN);
    let admitted = (0..minutes)
        .flat_map(|minute| [minute * 60; 2])
        .filter(|&now| limiter.admit(chat, now))
        .count();

    assert_eq!(admitted, super::sender::PER_NAME_PER_RUN as usize);
    assert!(limiter.admit(an_exception().spec(), minutes * 60));
}

fn chat_opened() -> TelemetryEvent {
    TelemetryEvent::ChatOpened {
        latency_ms: 150,
        client: super::client::ClientKind::RuneWeb,
    }
}

pub(crate) fn a_panic() -> super::crash::Panic {
    super::crash::Panic {
        thread: "main".into(),
        location: "src/app.rs:1:1".into(),
        message: "boom".into(),
        backtrace: String::new(),
        addressed_backtrace: String::new(),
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

pub(crate) fn grant_errors(telemetry: &Telemetry) {
    telemetry
        .update(&ConsentChange {
            errors: Some(Choice::Granted),
            ..ConsentChange::default()
        })
        .unwrap();
}

#[test]
fn a_failure_in_this_process_names_its_version_os_and_surface() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    grant_errors(&telemetry);
    for event in [
        TelemetryEvent::AgentFailed(AgentFailure {
            agent: AgentKind::ClaudeAcp,
            class: AgentFailureClass::Timeout,
            stage: AgentStage::Initialize,
        }),
        TelemetryEvent::WriterUnhealthy {
            reason: WriterFailure::Io,
        },
        TelemetryEvent::UpdateFailed {
            stage: UpdateStage::Check,
        },
    ] {
        assert!(telemetry.record(event));
    }

    let sent = queued_properties(&telemetry);
    assert_eq!(sent.len(), 3);
    for properties in sent {
        assert_eq!(properties["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(properties["os"], Os::current().as_str());
        assert_eq!(properties["surface"], "server");
    }
}

#[test]
fn a_start_says_whether_error_reports_are_on() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    assert!(telemetry.record_app_started(420));
    grant_errors(&telemetry);
    assert!(telemetry.record_app_started(420));

    let start = |error_reports| {
        serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "os": Os::current().as_str(),
            "surface": "server",
            "startup_ms": 420,
            "error_reports": error_reports,
        })
    };
    assert_eq!(queued_properties(&telemetry), [start(false), start(true)]);
}

#[test]
fn a_start_is_not_sent_while_usage_stats_are_off() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    grant_errors(&telemetry);
    telemetry
        .update(&ConsentChange {
            usage: Some(Choice::Denied),
            ..ConsentChange::default()
        })
        .unwrap();

    assert!(!telemetry.record_app_started(420));
    assert_eq!(queued_names(&telemetry), ["telemetry_opted_out"]);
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

#[test]
fn a_host_that_wakes_after_the_spread_window_pings_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let noon = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
    let next_morning = Utc.with_ymd_and_hms(2026, 12, 21, 8, 0, 0).unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry.queue_daily_ping(noon);
    let batch = std::mem::take(&mut telemetry.pending.lock().queue);
    telemetry.mark_sent(&batch);

    telemetry.queue_daily_ping(next_morning);

    assert_eq!(queued_names(&telemetry), vec!["daily_ping"]);
}

pub(crate) fn noticed(dir: &Path) -> Telemetry {
    noticed_beside(dir, &dir.join("no-saved-chats"))
}

fn noticed_beside(dir: &Path, sessions_dir: &Path) -> Telemetry {
    let telemetry = open_beside(dir, sessions_dir);
    telemetry
        .update(&ConsentChange {
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
    telemetry
}

#[test]
fn usage_events_wait_for_the_notice() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry.record(TelemetryEvent::ChatStarted {
        agent: AgentKind::Custom,
    });
    telemetry.record(TelemetryEvent::ActiveDay);
    telemetry.count(Tick::TerminalOpened);

    assert!(queued_names(&telemetry).is_empty());
    assert_eq!(telemetry.tally.lock().terminals, 0);
}

#[test]
fn usage_events_stop_when_usage_is_denied() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    telemetry
        .update(&ConsentChange {
            usage: Some(Choice::Denied),
            ..ConsentChange::default()
        })
        .unwrap();
    std::mem::take(&mut telemetry.pending.lock().queue);

    telemetry.record(TelemetryEvent::ChatStarted {
        agent: AgentKind::Custom,
    });
    telemetry.record(TelemetryEvent::FirstTurn);

    assert!(queued_names(&telemetry).is_empty());
}

#[test]
fn milestones_leave_once_per_install_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    for _ in 0..3 {
        telemetry.record(TelemetryEvent::FirstChat);
        telemetry.record(TelemetryEvent::FirstTurn);
    }
    assert_eq!(queued_names(&telemetry), vec!["first_chat", "first_turn"]);
    let batch = std::mem::take(&mut telemetry.pending.lock().queue);
    telemetry.record(TelemetryEvent::FirstChat);
    assert!(
        queued_names(&telemetry).is_empty(),
        "an in-flight milestone is not queued twice"
    );
    telemetry.mark_sent(&batch);

    let restarted = open_without_off_switch(dir.path());
    restarted.record(TelemetryEvent::FirstChat);
    restarted.record(TelemetryEvent::FirstTurn);
    assert!(queued_names(&restarted).is_empty());
}

#[test]
fn an_unsent_milestone_is_queued_again_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    noticed(dir.path()).record(TelemetryEvent::FirstTurn);
    let restarted = open_without_off_switch(dir.path());
    restarted.record(TelemetryEvent::FirstTurn);
    assert_eq!(queued_names(&restarted), vec!["first_turn"]);
}

#[test]
fn active_day_leaves_once_per_utc_day() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    telemetry.record(TelemetryEvent::ActiveDay);
    telemetry.record(TelemetryEvent::ActiveDay);
    let batch = std::mem::take(&mut telemetry.pending.lock().queue);
    assert_eq!(batch.len(), 1);
    telemetry.mark_sent(&batch);
    telemetry.record(TelemetryEvent::ActiveDay);
    assert!(queued_names(&telemetry).is_empty());
    assert_eq!(
        telemetry.state.lock().last_active_day,
        Some(utc_day(batch[0].timestamp))
    );
}

#[test]
fn a_milestone_dropped_by_a_consent_change_can_be_queued_again() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    telemetry.record(TelemetryEvent::FirstChat);
    for usage in [Choice::Denied, Choice::Granted] {
        telemetry
            .update(&ConsentChange {
                usage: Some(usage),
                ..ConsentChange::default()
            })
            .unwrap();
    }
    telemetry.record(TelemetryEvent::FirstChat);
    assert_eq!(
        queued_names(&telemetry),
        vec!["telemetry_opted_out", "first_chat"]
    );
}

#[test]
fn a_forced_heartbeat_sends_the_saved_week_and_starts_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let monday = Utc.with_ymd_and_hms(2026, 12, 21, 9, 0, 0).unwrap();
    let telemetry = noticed(dir.path());
    telemetry.count(Tick::TerminalOpened);
    telemetry.count(Tick::SubagentStarted);
    telemetry.tick_heartbeat(monday);
    assert!(
        queued_names(&telemetry).is_empty(),
        "the week has just begun"
    );

    let restarted = open_without_off_switch(dir.path());
    restarted
        .heartbeat_forced
        .store(true, std::sync::atomic::Ordering::Relaxed);
    restarted.tick_heartbeat(monday);

    let queue = std::mem::take(&mut restarted.pending.lock().queue);
    let [sent] = queue.as_slice() else {
        panic!("one heartbeat, got {queue:?}");
    };
    let props = sent.event.properties();
    assert_eq!(props["terminals_7d"], 1);
    assert_eq!(props["subagents_7d"], 1);
    restarted.save_tally();
    assert_eq!(heartbeat::load(dir.path()).terminals, 0);
}

#[test]
fn the_heartbeat_is_due_seven_utc_days_after_the_week_began() {
    let dir = tempfile::tempdir().unwrap();
    let start = Utc.with_ymd_and_hms(2026, 12, 21, 9, 0, 0).unwrap();
    let telemetry = noticed(dir.path());
    telemetry.tick_heartbeat(start);
    telemetry.tick_heartbeat(start + chrono::Duration::days(6));
    assert!(queued_names(&telemetry).is_empty());
    telemetry.tick_heartbeat(start + chrono::Duration::days(7));
    assert_eq!(queued_names(&telemetry), vec!["heartbeat"]);
}

fn record_activation(telemetry: &Telemetry) {
    telemetry.record(TelemetryEvent::InstallFirstSeen {
        first_version: Version::current(),
    });
    telemetry.record(TelemetryEvent::FirstChat);
    telemetry.record(TelemetryEvent::FirstTurn);
}

fn save_a_chat(sessions_dir: &Path) {
    std::fs::create_dir_all(sessions_dir.join(uuid::Uuid::new_v4().to_string())).unwrap();
}

#[test]
fn an_upgraded_install_with_saved_chats_sends_only_install_first_seen() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    save_a_chat(sessions.path());
    let telemetry = noticed_beside(dir.path(), sessions.path());
    record_activation(&telemetry);
    assert_eq!(queued_names(&telemetry), vec!["install_first_seen"]);

    let restarted = open_beside(dir.path(), &dir.path().join("elsewhere"));
    restarted.record(TelemetryEvent::FirstChat);
    assert!(
        queued_names(&restarted).is_empty(),
        "the silent marks are saved"
    );
}

#[test]
fn a_chat_that_is_only_in_the_older_history_counts_as_a_saved_chat() {
    let (state_dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let had_chats = || super::had_chats(state_dir.path(), sessions.path());
    assert!(!had_chats());

    let older =
        crate::acp::ChatHistoryStore::open(state_dir.path().join("acp-chat-history")).unwrap();
    assert!(
        !had_chats(),
        "the desktop app creates an empty store at every start"
    );

    let chat = serde_json::json!({
        "metadata": {
            "id": "legacy-1",
            "agentId": "agent-1",
            "title": "Legacy",
            "cwd": "/tmp",
            "projectId": "project-1",
            "createdAt": 1,
            "lastActivityAt": 2,
            "messageCount": 0,
            "lastSeq": 0,
            "status": "closed",
        },
        "messages": [],
    });
    older.save("legacy-1", chat).unwrap();
    assert!(had_chats());
}

#[test]
fn a_new_install_sends_every_activation_milestone() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(sessions.path().join("sessions.json"), "{}").unwrap();
    std::fs::create_dir(sessions.path().join("not-a-chat")).unwrap();
    noticed_beside(dir.path(), sessions.path());
    save_a_chat(sessions.path());

    let restarted = open_beside(dir.path(), sessions.path());
    record_activation(&restarted);
    assert_eq!(
        queued_names(&restarted),
        vec!["install_first_seen", "first_chat", "first_turn"],
        "a chat saved after milestones began is the first one"
    );
}

#[cfg(unix)]
#[test]
fn a_state_file_that_cannot_be_read_is_left_in_place_and_nothing_is_sent() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let held = dir.path().join("held");
    std::fs::create_dir(&held).unwrap();
    std::fs::write(held.join("choices"), "usage granted").unwrap();
    let path = state::state_path(dir.path());
    std::os::unix::fs::symlink(&held, &path).unwrap();

    let telemetry = open_beside(dir.path(), sessions.path());
    record_activation(&telemetry);

    assert!(queued_names(&telemetry).is_empty());
    assert_eq!(
        std::fs::read_link(&path).unwrap(),
        held,
        "state.json was not replaced"
    );
    assert_eq!(
        std::fs::read_to_string(held.join("choices")).unwrap(),
        "usage granted"
    );
}

#[test]
fn the_owner_link_waits_for_the_notice_and_never_leaves_when_usage_is_denied() {
    let owner = || {
        TelemetryEvent::InstallOwnerObserved(
            OwnerHash::parse(&"0123456789abcdef".repeat(4)).unwrap(),
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());

    telemetry.record(owner());
    assert!(queued_names(&telemetry).is_empty(), "before the notice");

    telemetry
        .update(&ConsentChange {
            usage: Some(Choice::Denied),
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
    telemetry.record(owner());
    assert!(queued_names(&telemetry).is_empty(), "usage denied");
    assert!(!may_leave(&telemetry, "install_owner_observed"));

    telemetry
        .update(&ConsentChange {
            usage: Some(Choice::Granted),
            ..ConsentChange::default()
        })
        .unwrap();
    telemetry.record(owner());
    assert_eq!(queued_names(&telemetry), vec!["install_owner_observed"]);
}

#[test]
fn reset_install_id_mints_a_new_id_and_persists_it() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let before = telemetry.view().install_id;
    let after = telemetry
        .update(&ConsentChange {
            reset_install_id: Some(true),
            ..ConsentChange::default()
        })
        .unwrap()
        .install_id;
    assert_ne!(after, before);
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state::state_path(dir.path())).unwrap())
            .unwrap();
    assert_eq!(on_disk["install_id"], after.as_str());
    assert_eq!(open_without_off_switch(dir.path()).view().install_id, after);
}

fn usage(choice: Choice, consent_count: Option<u64>) -> ConsentChange {
    ConsentChange {
        usage: Some(choice),
        consent_count,
        ..ConsentChange::default()
    }
}

#[test]
fn a_grant_older_than_the_last_refusal_is_ignored_and_a_newer_one_applies() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    let acted_on = telemetry.view().consent_count;
    let refused = telemetry.update(&usage(Choice::Denied, None)).unwrap();

    let late = telemetry
        .update(&usage(Choice::Granted, Some(acted_on)))
        .unwrap();
    assert_eq!(late.usage, Choice::Denied);
    record_activation(&telemetry);
    assert_eq!(queued_names(&telemetry), vec!["telemetry_opted_out"]);

    let restarted = open_without_off_switch(dir.path());
    let late = restarted
        .update(&usage(Choice::Granted, Some(acted_on)))
        .unwrap();
    assert_eq!(late.usage, Choice::Denied, "the count survives a restart");

    let asked_after = restarted
        .update(&usage(Choice::Granted, Some(refused.consent_count)))
        .unwrap();
    assert_eq!(asked_after.usage, Choice::Granted);
}

#[test]
fn a_stale_grant_is_ignored_for_the_refused_field_only() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let acted_on = telemetry.view().consent_count;
    telemetry
        .update(&ConsentChange {
            anonymous: Some(false),
            errors: Some(Choice::Denied),
            ..ConsentChange::default()
        })
        .unwrap();

    let view = telemetry
        .update(&ConsentChange {
            anonymous: Some(true),
            usage: Some(Choice::Granted),
            errors: Some(Choice::Granted),
            noticed: Some(true),
            consent_count: Some(acted_on),
            ..ConsentChange::default()
        })
        .unwrap();

    assert_eq!(
        (view.anonymous, view.usage, view.errors),
        (false, Choice::Granted, Choice::Denied)
    );
}

#[test]
fn a_refusal_applies_whatever_count_it_carries() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    telemetry.update(&usage(Choice::Denied, None)).unwrap();
    telemetry.update(&usage(Choice::Granted, None)).unwrap();
    let view = telemetry.update(&usage(Choice::Denied, Some(0))).unwrap();
    assert_eq!(view.usage, Choice::Denied);
}

#[test]
fn a_grant_without_a_count_applies_as_older_apps_expect() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    telemetry.update(&usage(Choice::Denied, None)).unwrap();
    let view = telemetry.update(&usage(Choice::Granted, None)).unwrap();
    assert_eq!(view.usage, Choice::Granted);
}

#[test]
fn a_reset_keeps_the_last_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    let acted_on = telemetry.view().consent_count;
    let refused = telemetry.update(&usage(Choice::Denied, None)).unwrap();
    reset_install_id(&telemetry);

    let view = telemetry
        .update(&usage(Choice::Granted, Some(acted_on)))
        .unwrap();

    assert_eq!(view.usage, Choice::Denied);
    assert_eq!(view.consent_count, refused.consent_count + 1);
}

#[test]
fn only_a_change_that_answers_a_field_is_counted_and_once() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    reset_install_id(&telemetry);
    telemetry.update(&ConsentChange::default()).unwrap();
    assert_eq!(telemetry.view().consent_count, 0);
    let view = telemetry
        .update(&ConsentChange {
            anonymous: Some(false),
            usage: Some(Choice::Denied),
            errors: Some(Choice::Granted),
            ..ConsentChange::default()
        })
        .unwrap();
    assert_eq!(view.consent_count, 1);
}

#[test]
fn a_count_read_before_the_state_file_was_replaced_does_not_outrank_a_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    telemetry.update(&usage(Choice::Denied, None)).unwrap();
    let view = telemetry.update(&usage(Choice::Granted, Some(57))).unwrap();
    assert_eq!(view.usage, Choice::Denied);
}

fn files_holding(dir: &Path, needle: &str) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            if path.is_dir() {
                files_holding(&path, needle)
            } else {
                usize::from(std::fs::read_to_string(&path).unwrap().contains(needle))
            }
        })
        .sum()
}

fn reset_install_id(telemetry: &Telemetry) {
    telemetry
        .update(&ConsentChange {
            reset_install_id: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
}

#[test]
fn a_reset_deletes_everything_that_carries_the_old_id_and_starts_its_history_over() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    grant_errors(&telemetry);
    let old = telemetry.view().install_id;
    let record_usage = || {
        record_activation(&telemetry);
        telemetry.record(TelemetryEvent::ActiveDay);
    };
    record_usage();
    let sent = std::mem::take(&mut telemetry.pending.lock().queue);
    telemetry.mark_sent(&sent);
    telemetry.count(Tick::TerminalOpened);
    telemetry.tick_heartbeat(Utc::now());
    telemetry.queue_daily_ping(Utc::now());
    telemetry.record(TelemetryEvent::InstallOwnerObserved(
        OwnerHash::parse(&"0123456789abcdef".repeat(4)).unwrap(),
    ));
    let unsent = telemetry.pending.lock().queue.clone();
    telemetry.spool_unsent(&unsent).unwrap();
    super::crash::record(&telemetry, &a_panic());
    std::fs::write(
        dir.path().join("state.json.corrupt-1"),
        format!(r#"{{"install_id":"{old}","#),
    )
    .unwrap();
    assert_eq!(
        files_holding(dir.path(), &old),
        4,
        "state.json, a spooled batch, a crash record and a corrupt copy"
    );

    reset_install_id(&telemetry);

    assert_eq!(files_holding(dir.path(), &old), 0);
    assert_eq!(queued_names(&telemetry), vec!["daily_ping"]);
    let spooled = super::spool::pending(&dir.path().join("spool"));
    let [batch] = spooled.as_slice() else {
        panic!("one spooled batch, got {spooled:?}");
    };
    let batch: serde_json::Value = serde_json::from_slice(&std::fs::read(batch).unwrap()).unwrap();
    assert_eq!(batch["batch"].as_array().unwrap().len(), 1);
    assert_eq!(batch["batch"][0]["event"], "daily_ping");
    assert_eq!(telemetry.tally.lock().terminals, 0);
    assert_eq!(heartbeat::load(dir.path()).terminals, 0);
    record_usage();
    assert_eq!(
        queued_names(&telemetry),
        vec![
            "daily_ping",
            "install_first_seen",
            "first_chat",
            "first_turn",
            "active_day"
        ],
        "the new ID has its own milestones"
    );
}

#[test]
fn a_batch_in_flight_during_a_reset_neither_brings_the_old_id_back_nor_marks_the_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = noticed(dir.path());
    let old = telemetry.view().install_id;
    telemetry.record(TelemetryEvent::FirstChat);
    let in_flight = std::mem::take(&mut telemetry.pending.lock().queue);

    reset_install_id(&telemetry);
    telemetry.record(TelemetryEvent::FirstChat);
    telemetry.spool_unsent(&in_flight).unwrap();
    telemetry.mark_sent(&in_flight);
    telemetry.record(TelemetryEvent::FirstChat);

    assert_eq!(files_holding(dir.path(), &old), 0);
    assert_eq!(queued_names(&telemetry), vec!["first_chat"]);
    let new_batch = std::mem::take(&mut telemetry.pending.lock().queue);
    telemetry.mark_sent(&new_batch);
    telemetry.record(TelemetryEvent::FirstChat);
    assert!(
        queued_names(&telemetry).is_empty(),
        "sent once under the new ID"
    );
}

#[test]
fn a_server_prints_the_notice_on_every_start_until_an_app_records_it() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    assert!(telemetry.print_notice_if_unrecorded());
    assert_eq!(telemetry.view().noticed_at_ms, None);
    assert!(open_without_off_switch(dir.path()).print_notice_if_unrecorded());
    telemetry
        .update(&ConsentChange {
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
    assert!(!telemetry.print_notice_if_unrecorded());
    assert!(!open_without_off_switch(dir.path()).print_notice_if_unrecorded());
}

#[test]
fn an_off_switch_skips_the_startup_notice() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    *telemetry.env.lock() = EnvSwitches {
        off: Some(OffSwitch::DoNotTrack),
    };
    assert!(!telemetry.print_notice_if_unrecorded());
    assert_eq!(telemetry.view().noticed_at_ms, None);
}
