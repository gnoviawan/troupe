use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::Router;
use chrono::Utc;
use serde_json::{json, Value};

use super::catalog::Os;
use super::crash::{self, CrashDrain, CrashRecord, MAX_AGE, MAX_FILES};
use super::sender::Transport;
use super::spool;
use super::state::InstallId;
use super::tests::{a_panic, grant_errors, open_without_off_switch};

const INSTALL_ID: &str = "6f1c2a52-6f2e-4e43-9d4b-3f1f0e6e2a11";

fn id(text: &str) -> InstallId {
    serde_json::from_value(json!(text)).unwrap()
}

/// Error reports are on.
fn current_id() -> Option<InstallId> {
    Some(id(INSTALL_ID))
}

#[derive(Clone)]
struct Ingest {
    status: Arc<AtomicU16>,
    bodies: Arc<parking_lot::Mutex<Vec<Value>>>,
}

async fn take(State(ingest): State<Ingest>, body: axum::body::Bytes) -> StatusCode {
    let status = StatusCode::from_u16(ingest.status.load(Ordering::SeqCst)).unwrap();
    if status.is_success() {
        ingest
            .bodies
            .lock()
            .push(serde_json::from_slice(&body).unwrap());
    }
    status
}

async fn ingest(status: u16) -> (Ingest, Transport) {
    let ingest = Ingest {
        status: Arc::new(AtomicU16::new(status)),
        bodies: Arc::default(),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/batch", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/batch", post(take))
        .with_state(ingest.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (ingest, Transport::new(url).unwrap())
}

fn event(tag: &str) -> Value {
    json!({ "event": "$exception", "distinct_id": INSTALL_ID, "tag": tag })
}

fn record(age_ms: i64, tag: &str) -> CrashRecord {
    CrashRecord {
        captured_at_ms: Utc::now().timestamp_millis() - age_ms,
        event: event(tag),
    }
}

/// The one crash record that a panic of this build leaves.
fn recorded_panic(dir: &std::path::Path) -> CrashRecord {
    let telemetry = open_without_off_switch(dir);
    grant_errors(&telemetry);
    crash::record(&telemetry, &a_panic());
    let files: Vec<_> = std::fs::read_dir(dir.join("spool"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| crash::is_crash_file(path))
        .collect();
    let [file] = files.as_slice() else {
        panic!("one crash file, got {files:?}");
    };
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

/// What the next start sends for `record`.
async fn sent_for(mut record: CrashRecord) -> Value {
    record.event["distinct_id"] = json!(INSTALL_ID);
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record).unwrap();
    let (ingest, transport) = ingest(200).await;
    crash::drain(dir.path(), &transport, current_id).await;
    let bodies = ingest.bodies.lock();
    assert_eq!(bodies.len(), 1);
    bodies[0]["batch"][0]["properties"].clone()
}

#[tokio::test]
async fn a_crash_of_one_version_that_the_next_one_sends_names_the_version_that_crashed() {
    let dir = tempfile::tempdir().unwrap();
    let mut record = recorded_panic(dir.path());
    let properties = &mut record.event["properties"];
    assert_eq!(properties["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(properties["os"], Os::current().as_str());
    assert_eq!(properties["surface"], "server");

    // As if an older version, a desktop app, had written the file.
    properties["version"] = json!("0.0.9");
    properties["os"] = json!("other");
    properties["surface"] = json!("desktop");
    let expected = properties.clone();

    assert_eq!(sent_for(record).await, expected);
}

#[tokio::test]
async fn a_crash_file_from_before_versions_were_recorded_is_sent_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut record = recorded_panic(dir.path());
    let properties = record.event["properties"].as_object_mut().unwrap();
    for key in ["version", "os", "surface"] {
        properties.remove(key).unwrap();
    }
    let expected = Value::Object(properties.clone());

    assert_eq!(sent_for(record).await, expected);
}

fn crash_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| crash::is_crash_file(&entry.path()))
        .count()
}

#[tokio::test]
async fn a_crash_captured_with_consent_is_sent_once_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(0, "granted")).unwrap();
    let (ingest, transport) = ingest(200).await;

    let first = crash::drain(dir.path(), &transport, current_id).await;
    let second = crash::drain(dir.path(), &transport, current_id).await;

    assert_eq!(
        first,
        CrashDrain {
            delivered: 1,
            removed: 0,
            stalled: false
        }
    );
    assert_eq!(second, CrashDrain::default());
    assert_eq!(
        *ingest.bodies.lock(),
        vec![json!({ "batch": [event("granted")] })]
    );
    assert_eq!(crash_files(dir.path()), 0);
}

#[tokio::test]
async fn a_crash_waits_on_disk_while_error_reports_are_off() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(0, "granted")).unwrap();
    let (ingest, transport) = ingest(200).await;

    let drained = crash::drain(dir.path(), &transport, || None).await;

    assert_eq!(drained, CrashDrain::default());
    assert!(ingest.bodies.lock().is_empty());
    assert_eq!(crash_files(dir.path()), 1);
}

#[tokio::test]
async fn turning_error_reports_off_mid_drain_stops_sending() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(2_000, "first")).unwrap();
    crash::write(dir.path(), &record(1_000, "second")).unwrap();
    let (ingest, transport) = ingest(200).await;
    // Each report is checked twice: when it is picked and right before its send.
    let checks = std::cell::Cell::new(0);

    let drained = crash::drain(dir.path(), &transport, || {
        checks.set(checks.get() + 1);
        current_id().filter(|_| checks.get() <= 2)
    })
    .await;

    assert_eq!(drained.delivered, 1);
    assert_eq!(ingest.bodies.lock()[0]["batch"][0]["tag"], "first");
    assert_eq!(crash_files(dir.path()), 1);
}

#[tokio::test]
async fn turning_error_reports_off_right_before_a_send_withholds_the_report() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(2_000, "first")).unwrap();
    crash::write(dir.path(), &record(1_000, "second")).unwrap();
    let (ingest, transport) = ingest(200).await;
    let checks = std::cell::Cell::new(0);

    let drained = crash::drain(dir.path(), &transport, || {
        checks.set(checks.get() + 1);
        current_id().filter(|_| checks.get() == 1)
    })
    .await;

    assert_eq!(drained.delivered, 0);
    assert_eq!(drained.removed, 1);
    assert!(ingest.bodies.lock().is_empty());
    assert_eq!(crash_files(dir.path()), 1);
}

#[tokio::test]
async fn a_crash_deleted_mid_drain_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(2_000, "first")).unwrap();
    crash::write(dir.path(), &record(1_000, "second")).unwrap();
    let (ingest, transport) = ingest(200).await;
    let checks = std::cell::Cell::new(0);

    let drained = crash::drain(dir.path(), &transport, || {
        checks.set(checks.get() + 1);
        if checks.get() == 3 {
            crash::clear(dir.path());
        }
        current_id()
    })
    .await;

    assert_eq!(checks.get(), 3);
    assert_eq!(drained.delivered, 1);
    assert_eq!(
        *ingest.bodies.lock(),
        vec![json!({ "batch": [event("first")] })]
    );
}

#[tokio::test]
async fn a_crash_that_carries_another_install_id_is_deleted_unsent() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(0, "written after the reset")).unwrap();
    let (ingest, transport) = ingest(200).await;

    let drained = crash::drain(dir.path(), &transport, || {
        Some(id("a1b2c3d4-0000-4000-8000-000000000000"))
    })
    .await;

    assert_eq!(drained.delivered, 0);
    assert_eq!(drained.removed, 1);
    assert!(ingest.bodies.lock().is_empty());
    assert_eq!(crash_files(dir.path()), 0);
}

#[tokio::test]
async fn a_crash_older_than_seven_days_is_deleted_unsent() {
    let dir = tempfile::tempdir().unwrap();
    let week_ms = i64::try_from(MAX_AGE.as_millis()).unwrap();
    crash::write(dir.path(), &record(week_ms + 1_000, "old")).unwrap();
    let (ingest, transport) = ingest(200).await;

    let drained = crash::drain(dir.path(), &transport, current_id).await;

    assert_eq!(drained.removed, 1);
    assert_eq!(drained.delivered, 0);
    assert!(ingest.bodies.lock().is_empty());
    assert_eq!(crash_files(dir.path()), 0);
}

#[tokio::test]
async fn only_the_newest_crashes_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    for age in 0..MAX_FILES + 5 {
        let age = i64::try_from(age).unwrap() * 1_000;
        crash::write(dir.path(), &record(age, "many")).unwrap();
    }
    let (_ingest, transport) = ingest(200).await;

    let drained = crash::drain(dir.path(), &transport, || None).await;

    assert_eq!(drained.removed, 5);
    assert_eq!(crash_files(dir.path()), MAX_FILES);
}

#[tokio::test]
async fn a_crash_is_kept_when_the_ingest_fails_and_sent_when_it_recovers() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(0, "retry")).unwrap();
    let (ingest, transport) = ingest(503).await;

    let failed = crash::drain(dir.path(), &transport, current_id).await;
    assert!(failed.stalled);
    assert_eq!(crash_files(dir.path()), 1);

    ingest.status.store(200, Ordering::SeqCst);
    let recovered = crash::drain(dir.path(), &transport, current_id).await;
    assert_eq!(recovered.delivered, 1);
    assert_eq!(crash_files(dir.path()), 0);
}

#[test]
fn the_batch_spool_never_picks_up_a_crash_record() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(0, "crash")).unwrap();
    let batch = spool::write(dir.path(), br#"{"batch":[]}"#).unwrap();

    assert_eq!(spool::pending(dir.path()), vec![batch]);
}

#[cfg(unix)]
#[test]
fn a_crash_record_is_readable_only_by_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = crash::write(dir.path(), &record(0, "mode")).unwrap();

    let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[tokio::test]
async fn a_half_written_crash_record_is_deleted_by_the_next_drain_and_by_clear() {
    let dir = tempfile::tempdir().unwrap();
    let orphan = dir.path().join(format!("{}left-by-a-crash.tmp", crash::PREFIX));
    std::fs::write(&orphan, b"{\"captured_at").unwrap();
    let (_ingest, transport) = ingest(200).await;

    let drained = crash::drain(dir.path(), &transport, current_id).await;
    assert_eq!(drained.removed, 1);
    assert!(!orphan.exists());

    std::fs::write(&orphan, b"{\"captured_at").unwrap();
    crash::clear(dir.path());
    assert!(!orphan.exists());
}

#[tokio::test]
async fn a_crash_the_ingest_rejects_is_deleted_unsent() {
    let dir = tempfile::tempdir().unwrap();
    crash::write(dir.path(), &record(0, "rejected")).unwrap();
    let (ingest, transport) = ingest(400).await;

    let drained = crash::drain(dir.path(), &transport, current_id).await;

    assert_eq!(drained, CrashDrain::default());
    assert!(ingest.bodies.lock().is_empty());
    assert_eq!(crash_files(dir.path()), 0);
}

#[test]
fn the_addresses_of_a_deep_backtrace_are_cut_at_a_whole_line() {
    fn recurse(depth: u32) -> String {
        let text = if depth == 0 {
            crash::addressed(&std::backtrace::Backtrace::force_capture())
        } else {
            recurse(depth - 1)
        };
        std::hint::black_box(text)
    }
    let text = recurse(2_000);

    assert!((60 * 1024..=64 * 1024).contains(&text.len()), "{}", text.len());
    let last = text.lines().last().unwrap();
    assert!(
        // macOS can print the function's name without its path.
        last.ends_with("::recurse")
            || last.ends_with(" - recurse")
            || last.contains("crash_tests.rs:"),
        "{last}"
    );
}

#[test]
fn a_quiet_panic_tells_only_its_place() {
    static LOGGED: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());
    crash::install_panic_hook(|panic| LOGGED.lock().push(panic.log_line()));
    let words = "to \u{e9}va@quiet-panic.example";
    let cut = std::hint::black_box(4);
    let place = crash::quietly(|| words[..cut].len()).unwrap_err();
    assert!(place.contains("crash_tests.rs") && !place.contains("quiet-panic"));
    let nothing = |lines: &[String]| lines.iter().all(|line| !line.contains("quiet-panic"));
    assert!(nothing(&LOGGED.lock()));
    assert_eq!(crash::quietly(|| words.len()), Ok(words.len()));
}
