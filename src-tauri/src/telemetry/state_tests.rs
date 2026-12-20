use std::path::Path;

use chrono::Utc;

use super::catalog::{Surface, TelemetryEvent};
use super::policy::{DisabledBy, EnvSwitches, OffSwitch};
use super::state::{self, Choice, TelemetryState};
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
fn a_fresh_host_mints_and_keeps_one_install_id() {
    let dir = tempfile::tempdir().unwrap();
    let first = open_without_off_switch(dir.path()).state.lock().clone();
    let second = open_without_off_switch(dir.path()).state.lock().clone();
    assert_eq!(first.install_id, second.install_id);
    assert_eq!(
        (
            first.anonymous,
            first.usage,
            first.errors,
            first.noticed_at_ms
        ),
        (true, Choice::Granted, Choice::Undecided, None)
    );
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
    telemetry.queue_daily_ping();
    assert_eq!(queued_names(&telemetry), vec!["daily_ping"]);

    telemetry
        .update(&ConsentChange {
            anonymous: Some(false),
            ..ConsentChange::default()
        })
        .unwrap();
    telemetry.queue_daily_ping();

    assert!(queued_names(&telemetry).is_empty());
}

#[test]
fn the_daily_ping_is_queued_once_and_not_again_after_it_was_sent_today() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    telemetry.queue_daily_ping();
    telemetry.queue_daily_ping();
    let batch = std::mem::take(&mut telemetry.pending.lock().queue);
    assert_eq!(batch.len(), 1);

    telemetry.mark_pinged(&batch);
    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_ping();

    assert_eq!(
        restarted.state.lock().last_ping_day,
        Some(utc_day(Utc::now()))
    );
    assert!(queued_names(&restarted).is_empty());
}

#[test]
fn an_unsent_ping_is_queued_again_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    open_without_off_switch(dir.path()).queue_daily_ping();
    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_ping();
    assert_eq!(queued_names(&restarted), vec!["daily_ping"]);
}

#[test]
fn an_off_switch_blocks_recording_and_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    *telemetry.env.lock() = EnvSwitches {
        off: Some(OffSwitch::Ci("CI")),
    };
    telemetry.queue_daily_ping();
    assert!(queued_names(&telemetry).is_empty());
    assert_eq!(telemetry.view().disabled_by, Some(DisabledBy::Ci));
    assert_eq!(telemetry.view().disabled_by_var.as_deref(), Some("CI"));
}

#[test]
fn a_corrupt_state_file_is_replaced_with_a_fresh_one() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(state::state_path(dir.path()), "{not json").unwrap();
    let state = state::load_or_create(dir.path());
    let reread: TelemetryState =
        serde_json::from_str(&std::fs::read_to_string(state::state_path(dir.path())).unwrap())
            .unwrap();
    assert_eq!(reread, state);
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
