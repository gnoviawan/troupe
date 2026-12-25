//! What leaves the queue, and what stays, when consent, the network or the
//! disk changes around a send.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::Router;
use chrono::Utc;
use serde_json::{json, Value};

use super::agent_usage::{self, FinishedTurn};
use super::catalog::{AcquisitionSource, AgentKind, TelemetryEvent};
use super::heartbeat::{self, Tick};
use super::model_kind::ModelKind;
use super::sender::Transport;
use super::state::{self, Choice};
use super::tests::{open_without_off_switch, queued_names, sender_woken};
use super::{spool, ConsentChange, Flushed, Telemetry};

/// Answers every batch with `status`, except the first while `hang` is set.
#[derive(Clone)]
struct Ingest {
    status: Arc<AtomicU16>,
    hang: Arc<AtomicBool>,
    batches: Arc<parking_lot::Mutex<Vec<Value>>>,
}

async fn take(State(ingest): State<Ingest>, body: axum::body::Bytes) -> StatusCode {
    let batch: Value = serde_json::from_slice(&body).unwrap();
    ingest.batches.lock().push(batch["batch"].clone());
    if ingest.hang.swap(false, Ordering::SeqCst) {
        std::future::pending::<()>().await;
    }
    StatusCode::from_u16(ingest.status.load(Ordering::SeqCst)).unwrap()
}

impl Ingest {
    async fn start(telemetry: &Telemetry, status: u16) -> (Self, Transport) {
        let ingest = Self {
            status: Arc::new(AtomicU16::new(status)),
            hang: Arc::default(),
            batches: Arc::default(),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/batch", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/batch", post(take))
            .with_state(ingest.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let transport = Transport::new(url)
            .unwrap()
            .stopped_by(Arc::clone(&telemetry.withdrawn));
        (ingest, transport)
    }

    /// The event names of each batch, in the order they arrived.
    fn names(&self) -> Vec<Vec<String>> {
        let name = |event: &Value| event["event"].as_str().unwrap().to_string();
        self.batches
            .lock()
            .iter()
            .map(|batch| batch.as_array().unwrap().iter().map(name).collect())
            .collect()
    }

    async fn first_batch_arrived(&self) {
        while self.batches.lock().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

fn with_usage_on(dir: &Path) -> Telemetry {
    let telemetry = open_without_off_switch(dir);
    telemetry
        .update(&ConsentChange {
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
    telemetry
}

fn usage(choice: Choice) -> ConsentChange {
    ConsentChange {
        usage: Some(choice),
        ..ConsentChange::default()
    }
}

fn reset_id() -> ConsentChange {
    ConsentChange {
        reset_install_id: Some(true),
        ..ConsentChange::default()
    }
}

fn queue_yesterdays_turn(telemetry: &Telemetry) {
    let now = Utc::now();
    let turn = FinishedTurn {
        agent: AgentKind::ClaudeAcp,
        model: ModelKind::ClaudeOpus5_6,
        tokens: Vec::new(),
    };
    assert!(telemetry.count_agent_turn(turn, now - chrono::Duration::days(1)));
    telemetry.save_daily_totals();
    telemetry.queue_daily_totals(now);
}

fn state_on_disk(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(state::state_path(dir)).unwrap()).unwrap()
}

/// A file where the spool folder goes, so no batch can be spooled.
fn block_the_spool(dir: &Path) {
    std::fs::write(dir.join("spool"), "").unwrap();
}

#[tokio::test]
async fn a_batch_already_taken_does_not_leave_after_usage_was_turned_off_or_the_id_reset() {
    for change in [usage(Choice::Denied), reset_id()] {
        let dir = tempfile::tempdir().unwrap();
        let telemetry = with_usage_on(dir.path());
        let (ingest, transport) = Ingest::start(&telemetry, 200).await;
        telemetry.record(TelemetryEvent::ChatStarted {
            agent: AgentKind::Custom,
        });
        telemetry.record(TelemetryEvent::FirstChat);
        queue_yesterdays_turn(&telemetry);
        let taken = std::mem::take(&mut telemetry.pending.lock().queue);
        assert_eq!(taken.len(), 3);

        telemetry.update(&change).unwrap();
        telemetry.pending.lock().queue = taken;

        assert_eq!(telemetry.flush(&transport).await, Flushed::Empty);
        assert_eq!(ingest.names(), Vec::<Vec<String>>::new());
        assert_eq!(state_on_disk(dir.path())["reached"]["first_chat"], false);
    }
}

#[tokio::test]
async fn turns_and_tokens_stay_on_disk_until_they_are_delivered_or_spooled() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (ingest, transport) = Ingest::start(&telemetry, 500).await;
    let stored = dir.path().join(agent_usage::FILE);
    block_the_spool(dir.path());
    queue_yesterdays_turn(&telemetry);
    assert_eq!(telemetry.flush(&transport).await, Flushed::Kept);
    assert!(stored.exists());

    ingest.status.store(200, Ordering::SeqCst);
    telemetry.queue_daily_totals(Utc::now());
    assert_eq!(telemetry.flush(&transport).await, Flushed::Delivered);
    assert_eq!(ingest.names(), vec![vec!["agent_usage_daily"]; 2]);
    assert!(!stored.exists());
}

#[tokio::test]
async fn turning_usage_off_stops_a_send_that_has_no_reply_yet() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (ingest, transport) = Ingest::start(&telemetry, 200).await;
    ingest.hang.store(true, Ordering::SeqCst);
    telemetry.queue_daily_ping(Utc::now());
    telemetry.record(TelemetryEvent::FirstChat);

    tokio::join!(telemetry.flush(&transport), async {
        ingest.first_batch_arrived().await;
        telemetry.update(&usage(Choice::Denied)).unwrap();
    });

    assert_eq!(
        ingest.names(),
        [
            vec!["daily_ping", "first_chat"],
            vec!["daily_ping"],
            vec!["telemetry_opted_out"]
        ]
    );
    let batches = ingest.batches.lock().clone();
    assert_eq!(
        batches[0][0], batches[1][0],
        "the same ping, so the ingest can tell it is a resend"
    );

    telemetry.update(&usage(Choice::Granted)).unwrap();
    telemetry.record(TelemetryEvent::FirstChat);
    assert_eq!(
        queued_names(&telemetry),
        ["first_chat"],
        "the stopped milestone is not counted as sent"
    );
}

#[tokio::test]
async fn an_onboarding_answer_that_an_opt_out_stopped_can_be_given_again() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (ingest, transport) = Ingest::start(&telemetry, 200).await;
    let answer = ConsentChange {
        heard_from: Some(AcquisitionSource::Friend),
        ..usage(Choice::Granted)
    };
    ingest.hang.store(true, Ordering::SeqCst);
    telemetry.update(&answer).unwrap();

    tokio::join!(telemetry.flush(&transport), async {
        ingest.first_batch_arrived().await;
        telemetry.update(&usage(Choice::Denied)).unwrap();
    });
    assert_eq!(state_on_disk(dir.path())["acquisition_answered"], false);

    telemetry.update(&answer).unwrap();
    assert_eq!(telemetry.flush(&transport).await, Flushed::Delivered);
    telemetry.update(&answer).unwrap();
    assert_eq!(telemetry.flush(&transport).await, Flushed::Empty);

    assert_eq!(
        ingest.names(),
        [
            ["acquisition_answered"],
            ["telemetry_opted_out"],
            ["acquisition_answered"]
        ]
    );
    assert_eq!(state_on_disk(dir.path())["acquisition_answered"], true);
}

#[tokio::test]
async fn a_reset_stops_a_send_that_has_no_reply_yet() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (ingest, transport) = Ingest::start(&telemetry, 200).await;
    ingest.hang.store(true, Ordering::SeqCst);
    telemetry.record(TelemetryEvent::FirstTurn);

    tokio::join!(telemetry.flush(&transport), async {
        ingest.first_batch_arrived().await;
        telemetry.update(&reset_id()).unwrap();
        telemetry.record(TelemetryEvent::FirstChat);
    });

    assert_eq!(ingest.names(), [["first_turn"], ["first_chat"]]);
    let batches = ingest.batches.lock().clone();
    assert_eq!(
        batches[1][0]["distinct_id"],
        json!(telemetry.view().install_id)
    );
}

#[tokio::test]
async fn a_spooled_batch_of_an_old_install_id_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (ingest, transport) = Ingest::start(&telemetry, 200).await;
    let spool_dir = telemetry.spool_dir();
    for id in ["an-old-id".to_string(), telemetry.view().install_id] {
        let batch = json!({ "batch": [{ "event": "first_chat", "distinct_id": id }] });
        spool::write(&spool_dir, batch.to_string().as_bytes()).unwrap();
    }

    let keep = |name: &str, id: &str| telemetry.may_leave_now(name, id);
    spool::drain(&spool_dir, &transport, keep).await;

    assert_eq!(ingest.batches.lock().len(), 1);
    assert_eq!(
        ingest.batches.lock()[0][0]["distinct_id"],
        json!(telemetry.view().install_id)
    );
    assert!(spool::pending(&spool_dir).is_empty());
}

#[tokio::test]
async fn a_batch_that_can_be_neither_sent_nor_spooled_waits_for_the_next_send() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (ingest, transport) = Ingest::start(&telemetry, 500).await;
    block_the_spool(dir.path());
    telemetry.record(TelemetryEvent::FirstChat);

    assert_eq!(telemetry.flush(&transport).await, Flushed::Kept);
    assert_eq!(queued_names(&telemetry), ["first_chat"]);
    assert_eq!(state_on_disk(dir.path())["reached"]["first_chat"], false);
    telemetry.record(TelemetryEvent::FirstChat);
    assert_eq!(queued_names(&telemetry), ["first_chat"], "queued once");

    ingest.status.store(200, Ordering::SeqCst);
    assert_eq!(telemetry.flush(&transport).await, Flushed::Delivered);
    assert_eq!(state_on_disk(dir.path())["reached"]["first_chat"], true);
    let batches = ingest.batches.lock().clone();
    assert_eq!(batches[0], batches[1], "the same event, not a new one");
}

#[tokio::test]
async fn a_milestone_is_saved_as_sent_once_the_disk_works_again() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (_ingest, transport) = Ingest::start(&telemetry, 200).await;
    telemetry.record(TelemetryEvent::FirstChat);
    let in_the_way = dir.path().join("state.json.tmp");
    std::fs::create_dir(&in_the_way).unwrap();

    assert_eq!(telemetry.flush(&transport).await, Flushed::Delivered);
    assert_eq!(state_on_disk(dir.path())["reached"]["first_chat"], false);

    std::fs::remove_dir(&in_the_way).unwrap();
    telemetry.save_state_if_dirty();
    let restarted = open_without_off_switch(dir.path());
    restarted.record(TelemetryEvent::FirstChat);
    assert!(
        queued_names(&restarted).is_empty(),
        "not sent a second time"
    );
}

#[test]
fn a_tally_that_could_not_be_saved_is_saved_later_without_new_activity() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    telemetry.count(Tick::TerminalOpened);
    let in_the_way = dir.path().join("heartbeat.json.tmp");
    std::fs::create_dir(&in_the_way).unwrap();
    telemetry.tick_heartbeat(Utc::now());
    assert_eq!(heartbeat::load(dir.path()).terminals, 0);

    std::fs::remove_dir(&in_the_way).unwrap();
    telemetry.tick_heartbeat(Utc::now());

    assert_eq!(heartbeat::load(dir.path()).terminals, 1);
}

#[tokio::test]
async fn the_saved_week_stays_until_its_heartbeat_is_delivered() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    let (ingest, transport) = Ingest::start(&telemetry, 500).await;
    block_the_spool(dir.path());
    telemetry.count(Tick::TerminalOpened);
    telemetry.tick_heartbeat(Utc::now());
    telemetry.heartbeat_forced.store(true, Ordering::Relaxed);

    telemetry.tick_heartbeat(Utc::now());
    telemetry.flush(&transport).await;
    telemetry.save_tally();
    assert_eq!(queued_names(&telemetry), ["heartbeat"]);
    assert_eq!(heartbeat::load(dir.path()).terminals, 1);

    ingest.status.store(200, Ordering::SeqCst);
    telemetry.flush(&transport).await;
    telemetry.save_tally();
    assert_eq!(heartbeat::load(dir.path()).terminals, 0);
}

#[tokio::test]
async fn a_first_chat_and_a_first_prompt_leave_without_waiting_for_the_batch() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = with_usage_on(dir.path());
    telemetry.record(TelemetryEvent::ChatStarted {
        agent: AgentKind::Custom,
    });
    assert!(!sender_woken(&telemetry).await, "every chat has one");

    for event in [
        TelemetryEvent::FirstChat,
        TelemetryEvent::FirstTurn,
        TelemetryEvent::ActiveDay,
    ] {
        telemetry.record(event.clone());
        assert!(sender_woken(&telemetry).await, "{event:?}");
        telemetry.record(event.clone());
        assert!(!sender_woken(&telemetry).await, "a repeat of {event:?}");
    }
}
