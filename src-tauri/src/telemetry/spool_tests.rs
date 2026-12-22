use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::Router;

use super::sender::{classify_status, SendOutcome, Transport};
use super::spool::{self, Drained};

#[derive(Clone)]
struct Ingest {
    status: Arc<AtomicU16>,
    bodies: Arc<parking_lot::Mutex<Vec<Vec<u8>>>>,
    hits: Arc<AtomicUsize>,
}

async fn take(State(ingest): State<Ingest>, body: axum::body::Bytes) -> StatusCode {
    ingest.hits.fetch_add(1, Ordering::SeqCst);
    let status = StatusCode::from_u16(ingest.status.load(Ordering::SeqCst)).unwrap();
    if status.is_success() {
        ingest.bodies.lock().push(body.to_vec());
    }
    status
}

async fn ingest(status: u16) -> (Ingest, Transport) {
    let ingest = Ingest {
        status: Arc::new(AtomicU16::new(status)),
        bodies: Arc::default(),
        hits: Arc::default(),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/batch", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/batch", post(take))
        .with_state(ingest.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (ingest, Transport::new(url).unwrap())
}

const BODY: &[u8] =
    br#"{"batch":[{"event":"daily_ping","uuid":"6f1c2a52-6f2e-4e43-9d4b-3f1f0e6e2a11"}]}"#;

#[tokio::test]
async fn a_spooled_batch_is_sent_once_and_deleted_after_a_200() {
    let dir = tempfile::tempdir().unwrap();
    spool::write(dir.path(), BODY).unwrap();
    let (ingest, transport) = ingest(200).await;

    let first = spool::drain(dir.path(), &transport, |_, _| true).await;
    let second = spool::drain(dir.path(), &transport, |_, _| true).await;

    assert_eq!(
        first,
        Drained {
            delivered: 1,
            dropped: 0,
            stalled: false
        }
    );
    assert_eq!(second, Drained::default());
    assert_eq!(*ingest.bodies.lock(), vec![BODY.to_vec()]);
    assert!(spool::pending(dir.path()).is_empty());
}

#[tokio::test]
async fn a_spooled_batch_is_kept_after_a_500_and_sent_when_the_ingest_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let path = spool::write(dir.path(), BODY).unwrap();
    let (ingest, transport) = ingest(500).await;

    let failed = spool::drain(dir.path(), &transport, |_, _| true).await;
    assert_eq!(
        failed,
        Drained {
            delivered: 0,
            dropped: 0,
            stalled: true
        }
    );
    assert_eq!(spool::pending(dir.path()), vec![path]);
    assert_eq!(std::fs::read(&spool::pending(dir.path())[0]).unwrap(), BODY);

    ingest.status.store(200, Ordering::SeqCst);
    let recovered = spool::drain(dir.path(), &transport, |_, _| true).await;
    assert_eq!(
        recovered,
        Drained {
            delivered: 1,
            dropped: 0,
            stalled: false
        }
    );
    assert_eq!(*ingest.bodies.lock(), vec![BODY.to_vec()]);
    assert_eq!(ingest.hits.load(Ordering::SeqCst), 2);
    assert!(spool::pending(dir.path()).is_empty());
}

#[tokio::test]
async fn a_batch_the_ingest_rejects_is_dropped_not_retried() {
    let dir = tempfile::tempdir().unwrap();
    spool::write(dir.path(), BODY).unwrap();
    let (ingest, transport) = ingest(400).await;

    let drained = spool::drain(dir.path(), &transport, |_, _| true).await;

    assert_eq!(
        drained,
        Drained {
            delivered: 0,
            dropped: 1,
            stalled: false
        }
    );
    assert_eq!(ingest.hits.load(Ordering::SeqCst), 1);
    assert!(spool::pending(dir.path()).is_empty());
}

#[tokio::test]
async fn an_unreachable_ingest_keeps_every_batch() {
    let dir = tempfile::tempdir().unwrap();
    spool::write(dir.path(), BODY).unwrap();
    spool::write(dir.path(), BODY).unwrap();
    let transport = Transport::new("http://127.0.0.1:9/batch").unwrap();

    let drained = spool::drain(dir.path(), &transport, |_, _| true).await;

    assert_eq!(
        drained,
        Drained {
            delivered: 0,
            dropped: 0,
            stalled: true
        }
    );
    assert_eq!(spool::pending(dir.path()).len(), 2);
}

#[test]
fn the_spool_keeps_only_the_newest_batches() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..spool::MAX_FILES + 5 {
        spool::write(dir.path(), BODY).unwrap();
    }
    assert_eq!(spool::pending(dir.path()).len(), spool::MAX_FILES);
}

#[tokio::test]
async fn a_spooled_event_whose_tier_was_turned_off_is_removed_before_the_resend() {
    let dir = tempfile::tempdir().unwrap();
    let mixed = br#"{"batch":[{"event":"daily_ping","uuid":"6f1c2a52-6f2e-4e43-9d4b-3f1f0e6e2a11"},{"event":"telemetry_opted_out","uuid":"0d6b1e1c-1b55-4a4e-9a83-7c0f1f2b3c44"}]}"#;
    spool::write(dir.path(), mixed).unwrap();
    let (ingest, transport) = ingest(200).await;

    let drained = spool::drain(dir.path(), &transport, |name, _| name != "daily_ping").await;

    assert_eq!(
        drained,
        Drained {
            delivered: 1,
            dropped: 0,
            stalled: false
        }
    );
    assert_eq!(
        *ingest.bodies.lock(),
        vec![br#"{"batch":[{"event":"telemetry_opted_out","uuid":"0d6b1e1c-1b55-4a4e-9a83-7c0f1f2b3c44"}]}"#.to_vec()]
    );
    assert!(spool::pending(dir.path()).is_empty());
}

#[tokio::test]
async fn a_spooled_batch_with_nothing_left_to_send_is_deleted_unsent() {
    let dir = tempfile::tempdir().unwrap();
    spool::write(dir.path(), BODY).unwrap();
    let (ingest, transport) = ingest(200).await;

    let drained = spool::drain(dir.path(), &transport, |_, _| false).await;

    assert_eq!(
        drained,
        Drained {
            delivered: 0,
            dropped: 1,
            stalled: false
        }
    );
    assert_eq!(ingest.hits.load(Ordering::SeqCst), 0);
    assert!(spool::pending(dir.path()).is_empty());
}

#[test]
fn only_server_errors_are_retried_and_every_4xx_drops_the_batch() {
    let outcomes: Vec<(u16, SendOutcome)> = [200, 204, 400, 408, 413, 429, 500, 503]
        .into_iter()
        .map(|status| (status, classify_status(status)))
        .collect();
    assert_eq!(
        outcomes,
        vec![
            (200, SendOutcome::Delivered),
            (204, SendOutcome::Delivered),
            (400, SendOutcome::Drop("HTTP 400".into())),
            (408, SendOutcome::Drop("HTTP 408".into())),
            (413, SendOutcome::Drop("HTTP 413".into())),
            (429, SendOutcome::Drop("HTTP 429".into())),
            (500, SendOutcome::Retry("HTTP 500".into())),
            (503, SendOutcome::Retry("HTTP 503".into())),
        ]
    );
}

#[test]
fn a_tmp_left_by_a_crash_is_pruned_once_it_is_an_hour_old() {
    let dir = tempfile::tempdir().unwrap();
    let orphan = dir.path().join("0000000000001-orphan.tmp");
    let in_flight = dir.path().join("0000000000002-in-flight.tmp");
    std::fs::write(&orphan, BODY).unwrap();
    std::fs::write(&in_flight, BODY).unwrap();
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    std::fs::File::options()
        .write(true)
        .open(&orphan)
        .and_then(|file| file.set_modified(two_hours_ago))
        .unwrap();

    spool::write(dir.path(), BODY).unwrap();

    assert!(!orphan.exists(), "an hour-old tmp is an orphan");
    assert!(in_flight.exists(), "a fresh tmp may still be renamed");
}

#[cfg(unix)]
#[test]
fn a_spooled_batch_is_readable_only_by_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = spool::write(dir.path(), BODY).unwrap();
    let mode = std::fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

type Bodies = Arc<parking_lot::Mutex<Vec<Vec<u8>>>>;

/// Records each body, then never answers.
async fn silent_ingest() -> (Bodies, Transport) {
    let bodies = Bodies::default();
    let seen = Arc::clone(&bodies);
    let app = Router::new().route(
        "/batch",
        post(move |body: axum::body::Bytes| {
            seen.lock().push(body.to_vec());
            std::future::pending::<StatusCode>()
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/batch", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (bodies, Transport::new(url).unwrap())
}

#[tokio::test]
async fn withdrawn_consent_stops_a_resend_that_waits_for_its_reply() {
    let dir = tempfile::tempdir().unwrap();
    spool::write(dir.path(), BODY).unwrap();
    let withdrawn = Arc::new(tokio::sync::Notify::new());
    let (bodies, transport) = silent_ingest().await;
    let transport = transport.stopped_by(Arc::clone(&withdrawn));
    let allowed = std::sync::atomic::AtomicBool::new(true);

    let (drained, ()) = tokio::join!(
        spool::drain(dir.path(), &transport, |_, _| allowed
            .load(Ordering::SeqCst)),
        async {
            while bodies.lock().is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            allowed.store(false, Ordering::SeqCst);
            withdrawn.notify_waiters();
        }
    );

    assert_eq!(drained.dropped, 1, "it did not wait for the send timeout");
    assert_eq!(bodies.lock().len(), 1, "nothing was sent again");
    assert!(spool::pending(dir.path()).is_empty());
}
