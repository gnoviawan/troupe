use std::path::Path;
use std::sync::atomic::Ordering;

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};

use super::catalog::catalog_json;
use super::chat_opens::{
    ChatOpens, ChatsOpenedReport, BUCKETS, FILE, MAX_CHAT_OPENS, MAX_PER_BUCKET,
};
use super::client::ClientKind;
use super::daily::{self, DailyTotals};
use super::sender::Queued;
use super::state::Choice;
use super::tests::open_without_off_switch;
use super::{ConsentChange, Telemetry};

fn monday() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 21, 9, 0, 0).unwrap()
}

fn tuesday() -> DateTime<Utc> {
    monday() + Duration::days(1)
}

fn set_usage(telemetry: &Telemetry, usage: Choice) {
    telemetry
        .update(&ConsentChange {
            usage: Some(usage),
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
}

fn consented(dir: &Path) -> Telemetry {
    let telemetry = open_without_off_switch(dir);
    set_usage(&telemetry, Choice::Granted);
    telemetry
}

fn opens(client: ClientKind, latencies_ms: &[f64]) -> ChatsOpenedReport {
    ChatsOpenedReport {
        client,
        latencies_ms: latencies_ms.to_vec(),
    }
}

fn take_queue(telemetry: &Telemetry) -> Vec<Queued> {
    std::mem::take(&mut telemetry.pending.lock().queue)
}

/// The client and the counts of each queued event, in the order of [`BUCKETS`].
fn counts(queue: &[Queued]) -> Vec<(String, Vec<u64>)> {
    queue
        .iter()
        .map(|queued| {
            assert_eq!(queued.event.name(), "chat_opens_daily");
            let props = queued.event.properties();
            (
                props["client"].as_str().unwrap().to_string(),
                BUCKETS
                    .iter()
                    .map(|bucket| props[*bucket].as_u64().unwrap())
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn a_day_of_opens_becomes_one_event_per_client_after_the_day_ends() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    let first = [-3.0, 0.0, 99.9, 100.0, 199.0, 399.0, 400.0];
    let later = [700.0, 999.9, 1_000.0, 2_000.0, 4_999.0, 5_000.0, 9e9];
    telemetry.count_chat_opens(&opens(ClientKind::RuneWeb, &first), monday());
    telemetry.count_chat_opens(&opens(ClientKind::ReactDesktop, &[250.0]), monday());
    telemetry.count_chat_opens(&opens(ClientKind::RuneWeb, &later), monday());

    telemetry.queue_daily_totals(monday() + Duration::hours(14));
    assert!(take_queue(&telemetry).is_empty(), "still Monday");

    telemetry.queue_daily_totals(tuesday());
    let batch = take_queue(&telemetry);
    assert_eq!(
        counts(&batch),
        vec![
            ("rune-web".to_string(), vec![3, 2, 1, 1, 2, 1, 2, 2]),
            ("react-desktop".to_string(), vec![0, 0, 1, 0, 0, 0, 0, 0]),
        ]
    );
    assert_ne!(batch[0].uuid, batch[1].uuid);
    assert_eq!(batch[0].to_wire()["timestamp"], "2026-12-21T12:00:00.000Z");
}

#[test]
fn the_event_holds_the_client_and_whole_counts_only() {
    let mut expected = json!({ "client": ClientKind::VALUES });
    for bucket in BUCKETS {
        expected[bucket] = "integer".into();
    }
    assert_eq!(catalog_json()["chat_opens_daily"], expected);
}

#[test]
fn a_finished_day_survives_a_restart_and_is_sent_once() {
    let dir = tempfile::tempdir().unwrap();
    consented(dir.path()).count_chat_opens(&opens(ClientKind::RuneWeb, &[250.0]), monday());

    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_totals(tuesday());
    let batch = take_queue(&restarted);
    assert_eq!(batch.len(), 1);

    let after_crash = open_without_off_switch(dir.path());
    after_crash.queue_daily_totals(tuesday());
    after_crash.queue_daily_totals(tuesday());
    assert_eq!(take_queue(&after_crash), batch, "the same event id");

    after_crash.forget_sent_totals(&batch, tuesday());
    after_crash.queue_daily_totals(tuesday());
    assert!(take_queue(&after_crash).is_empty());
    assert!(!dir.path().join(FILE).exists());
}

#[test]
fn a_running_day_keeps_counting_after_a_forced_send() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    let one = opens(ClientKind::RuneWeb, &[250.0]);
    telemetry.count_chat_opens(&one, monday());
    telemetry.daily_totals_forced.store(true, Ordering::Relaxed);
    telemetry.queue_daily_totals(monday());
    let forced = take_queue(&telemetry);
    telemetry.forget_sent_totals(&forced, monday());

    telemetry.count_chat_opens(&one, monday());
    telemetry.queue_daily_totals(tuesday());
    let closed = take_queue(&telemetry);
    assert_eq!(closed[0].uuid, forced[0].uuid);
    assert_eq!(counts(&closed)[0].1[2], 2);
}

#[test]
fn nothing_is_counted_before_the_notice_or_while_usage_stats_are_off() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    let now = Utc::now();
    let one = opens(ClientKind::ReactWeb, &[250.0]);
    telemetry.count_chat_opens(&one, now);
    assert!(!dir.path().join(FILE).exists(), "before the notice");

    set_usage(&telemetry, Choice::Granted);
    telemetry.count_chat_opens(&one, now);
    assert!(dir.path().join(FILE).exists());

    set_usage(&telemetry, Choice::Denied);
    assert!(!dir.path().join(FILE).exists(), "an opt-out deletes them");
    telemetry.count_chat_opens(&one, now);
    set_usage(&telemetry, Choice::Granted);
    take_queue(&telemetry);
    telemetry.queue_daily_totals(now + Duration::days(1));
    assert!(take_queue(&telemetry).is_empty());
}

#[test]
fn a_reset_id_deletes_the_counts_of_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    let now = Utc::now();
    telemetry.count_chat_opens(&opens(ClientKind::ReactWeb, &[250.0]), now);
    telemetry
        .update(&ConsentChange {
            reset_install_id: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();

    assert!(!dir.path().join(FILE).exists());
    telemetry.queue_daily_totals(now + Duration::days(1));
    assert!(take_queue(&telemetry).is_empty());
}

#[test]
fn a_flood_of_opens_stops_at_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    let flood = opens(ClientKind::RuneWeb, &[120.0; MAX_CHAT_OPENS + 10]);
    telemetry.count_chat_opens(&flood, monday());
    let stored = daily::load::<ChatOpens>(dir.path());
    assert_eq!(stored.days[0].usage.opens[1], MAX_CHAT_OPENS as u32);

    for _ in 0..MAX_PER_BUCKET {
        telemetry.count_chat_opens(&flood, monday());
    }
    telemetry.queue_daily_totals(tuesday());
    let sent = counts(&take_queue(&telemetry));
    assert_eq!(
        sent[0].1,
        vec![0, u64::from(MAX_PER_BUCKET), 0, 0, 0, 0, 0, 0]
    );
}

#[test]
fn an_empty_report_starts_no_day() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    telemetry.count_chat_opens(&opens(ClientKind::RuneWeb, &[]), monday());
    assert!(!dir.path().join(FILE).exists());
}

#[test]
fn each_client_has_a_key_of_its_own() {
    let keys: Vec<String> = ClientKind::VALUES
        .iter()
        .filter_map(|wire| ClientKind::from_wire(wire))
        .map(|client| ChatOpens::none(client).key())
        .collect();
    assert_eq!(keys, ClientKind::VALUES);
}

#[test]
fn a_report_names_a_known_client_and_nothing_else() {
    let report = |body: Value| serde_json::from_value::<ChatsOpenedReport>(body);
    for client in ClientKind::VALUES {
        assert!(report(json!({ "client": client, "latencies_ms": [] })).is_ok());
    }
    assert!(report(json!({ "client": "/home/me", "latencies_ms": [] })).is_err());
    assert!(report(json!({ "client": "rune-web", "latencies_ms": [], "chat": "x" })).is_err());
}
