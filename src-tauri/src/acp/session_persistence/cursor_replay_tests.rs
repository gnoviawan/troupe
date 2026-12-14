//! `replay_after` with a cursor reads the logs backward to the cursor: the
//! same records as a full read, failing closed on a corrupt line it visits.

use super::cursor_replay::{forget_order_verdict, load_jsonl_after, replay_reads};
use super::*;
use serde_json::json;
use std::io::Write;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-cursor-replay-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn record(session_id: &str, seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_000 + seq,
        payload,
    }
}

/// A session of `count` records alternating between the message and the
/// tool log, every record a few hundred bytes or more so the log dwarfs the
/// backward reader's first 16 KiB block per file.
async fn session(label: &str, count: u64) -> (PathBuf, Arc<SessionPersistence>, String) {
    let root = temp_dir(label);
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    let session_id = format!("cursor-replay-{label}-{}", now_millis());
    persistence
        .register_session(SessionRegistration {
            session_id: session_id.clone(),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    for seq in 1..=count {
        let record = if seq % 3 == 0 {
            record(
                &session_id,
                seq,
                "tool_call",
                json!({"toolCallId": format!("t{seq}"), "title": "x".repeat(2_000)}),
            )
        } else {
            record(
                &session_id,
                seq,
                "message_chunk",
                json!({"role": "agent", "content": {"type": "text", "text": format!("m{seq} {}", "y".repeat(500))}}),
            )
        };
        persistence.enqueue_event(record).unwrap();
    }
    persistence.flush_session(&session_id).await.unwrap();
    (root, persistence, session_id)
}

fn log_path(persistence: &SessionPersistence, session_id: &str, file: &str) -> PathBuf {
    let metadata = persistence.metadata(session_id).unwrap();
    persistence
        .session_dir(&metadata.storage_key)
        .unwrap()
        .join(file)
}

#[tokio::test]
async fn cursor_read_returns_exactly_the_records_after_the_cursor() {
    let (root, persistence, sid) = session("exact", 300).await;
    let full = persistence.replay_after(&sid, 0).unwrap();
    assert_eq!(full.len(), 300);

    for cursor in [1u64, 2, 3, 150, 297, 299, 300] {
        let tail = persistence.replay_after(&sid, cursor).unwrap();
        let expected: Vec<u64> = full
            .iter()
            .map(|record| record.seq)
            .filter(|seq| *seq > cursor)
            .collect();
        assert_eq!(
            tail.iter().map(|record| record.seq).collect::<Vec<_>>(),
            expected,
            "cursor {cursor}"
        );
        // Same records, not just the same seqs.
        let start = usize::try_from(cursor).unwrap();
        assert_eq!(tail.as_slice(), &full[start..]);
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cursor_read_cost_follows_the_replay_not_the_log() {
    let (root, persistence, sid) = session("cost", 600).await;
    let total: u64 = [MESSAGES_FILE, TOOL_CALLS_FILE]
        .iter()
        .map(|file| {
            fs::metadata(log_path(&persistence, &sid, file))
                .unwrap()
                .len()
        })
        .sum();
    let before = replay_reads(&sid);

    let tail = persistence.replay_after(&sid, 590).unwrap();

    assert_eq!(tail.len(), 10);
    let read = replay_reads(&sid).bytes - before.bytes;
    assert!(
        read < total / 4,
        "a 10-record catch-up read {read} of {total} bytes"
    );
    fs::remove_dir_all(root).unwrap();
}

/// After a host restart no order verdict is cached: the first cursor read
/// checks the log's order once (a seq-only scan of the whole log), later
/// reads, and reads after more appends, cost only the tail.
#[tokio::test]
async fn the_order_check_runs_once_then_reads_follow_the_replay() {
    let (root, persistence, sid) = session("restart-cost", 600).await;
    let paths = [MESSAGES_FILE, TOOL_CALLS_FILE].map(|file| log_path(&persistence, &sid, file));
    let total: u64 = paths
        .iter()
        .map(|path| fs::metadata(path).unwrap().len())
        .sum();
    for path in &paths {
        forget_order_verdict(path);
    }

    let before = replay_reads(&sid);
    assert_eq!(persistence.replay_after(&sid, 590).unwrap().len(), 10);
    let first = replay_reads(&sid).bytes - before.bytes;
    assert!(
        first >= total,
        "the first read checks the whole log: {first} of {total}"
    );
    assert!(
        first < total + total / 4,
        "and then only the tail: {first} of {total}"
    );

    let before = replay_reads(&sid);
    assert_eq!(persistence.replay_after(&sid, 590).unwrap().len(), 10);
    let second = replay_reads(&sid).bytes - before.bytes;
    assert!(
        second < total / 4,
        "a cached verdict reads only the tail: {second} of {total}"
    );

    for seq in 601..=606 {
        persistence
            .enqueue_event(record(
                &sid,
                seq,
                "message_chunk",
                json!({"text": "z".repeat(500)}),
            ))
            .unwrap();
    }
    persistence.flush_session(&sid).await.unwrap();
    let before = replay_reads(&sid);
    let tail = persistence.replay_after(&sid, 600).unwrap();
    assert_eq!(
        tail.iter().map(|record| record.seq).collect::<Vec<_>>(),
        (601..=606).collect::<Vec<_>>()
    );
    let after_append = replay_reads(&sid).bytes - before.bytes;
    assert!(
        after_append < total / 4,
        "appends keep the verdict: {after_append} of {total}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cursor_beyond_the_log_is_a_stale_cursor() {
    let (root, persistence, sid) = session("stale", 5).await;
    assert!(matches!(
        persistence.replay_after(&sid, 6),
        Err(SessionPersistenceError::StaleCursor {
            cursor: 6,
            last_seq: 5
        })
    ));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_corrupt_line_anywhere_fails_closed_like_the_full_read() {
    let dir = temp_dir("corrupt-tail");
    let path = dir.join("log.jsonl");
    let mut file = fs::File::create(&path).unwrap();
    for seq in 1..=3u64 {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    writeln!(file, "{{not json").unwrap();
    for seq in 4..=5u64 {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    drop(file);

    assert!(matches!(
        load_jsonl_after(&path, "s", 2),
        Err(SessionPersistenceError::CorruptSession)
    ));
    // A foreign session's record is corrupt too, like `load_jsonl`.
    assert!(matches!(
        load_jsonl_after(&path, "other", 4),
        Err(SessionPersistenceError::CorruptSession)
    ));
    // A bad line before the stop line fails the order check, so the read
    // goes to the full path and fails closed exactly like it.
    assert!(matches!(
        load_jsonl_after(&path, "s", 4),
        Err(SessionPersistenceError::CorruptSession)
    ));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_log_is_an_error_like_the_full_read() {
    let dir = temp_dir("missing");
    let path = dir.join("absent.jsonl");
    assert!(load_jsonl_after(&path, "s", 1).is_err());
    assert!(load_jsonl(&path, "s", false).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_out_of_order_log_falls_back_to_the_full_read() {
    let dir = temp_dir("unordered");
    let path = dir.join("log.jsonl");
    let mut file = fs::File::create(&path).unwrap();
    // Seq 10 sits before seq 3: a backward read stopping at 3 for cursor 4
    // would miss it.
    for seq in [1u64, 2, 10, 3, 11] {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    drop(file);

    let read = load_jsonl_after(&path, "s", 4).unwrap();
    let mut seqs: Vec<u64> = read
        .iter()
        .map(|record| record.seq)
        .filter(|seq| *seq > 4)
        .collect();
    seqs.sort_unstable();
    assert_eq!(seqs, [10, 11]);

    let dup = dir.join("dup.jsonl");
    let mut file = fs::File::create(&dup).unwrap();
    for seq in [1u64, 5, 6, 6] {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    drop(file);
    // The full read hands the duplicate to `validate_and_sort`, which fails
    // it closed (and `replay_after`'s seq-intruder salvage takes over).
    let mut read = load_jsonl_after(&dup, "s", 4).unwrap();
    assert_eq!(read.len(), 4);
    assert!(validate_and_sort(&mut read).is_err());
    fs::remove_dir_all(dir).unwrap();
}

fn write_log(path: &Path, seqs: &[u64]) {
    let mut file = fs::File::create(path).unwrap();
    for &seq in seqs {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
}

/// The cursor read and the full read, each sorted, validated and cut at the
/// cursor the way `replay_after` does.
fn both_reads(path: &Path, cursor: u64) -> (Vec<PersistedEventRecord>, Vec<PersistedEventRecord>) {
    let finish = |mut records: Vec<PersistedEventRecord>| {
        validate_and_sort(&mut records).unwrap();
        records.retain(|record| record.seq > cursor);
        records
    };
    (
        finish(load_jsonl_after(path, "s", cursor).unwrap()),
        finish(load_jsonl(path, "s", false).unwrap()),
    )
}

/// Seq 10 sits before the stop line (seq 4 for cursor 4). The backward read
/// alone keeps 11, stops at 4 and never sees 10; the order check sends the
/// read to the full path, so 10 is not lost.
#[test]
fn an_inversion_before_the_stop_line_is_not_lost() {
    let dir = temp_dir("inversion");
    let path = dir.join("log.jsonl");
    write_log(&path, &[1, 2, 10, 3, 4, 11]);

    let (tail, full) = both_reads(&path, 4);
    assert_eq!(
        tail.iter().map(|record| record.seq).collect::<Vec<_>>(),
        [10, 11]
    );
    assert_eq!(tail, full);

    // A second read uses the cached "out of order" verdict and agrees.
    assert_eq!(both_reads(&path, 4).0, full);
    fs::remove_dir_all(dir).unwrap();
}

/// A log that turns out of order through a later append (a reused seq after
/// a crash) is caught by the incremental check of the appended bytes.
#[test]
fn an_append_that_breaks_the_order_is_caught() {
    let dir = temp_dir("append-inversion");
    let path = dir.join("log.jsonl");
    write_log(&path, &[1, 2, 3, 4, 5]);
    let (tail, _) = both_reads(&path, 3);
    assert_eq!(
        tail.iter().map(|record| record.seq).collect::<Vec<_>>(),
        [4, 5]
    );

    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    // 104 and 106, then 50 and 51 reused below the file's max.
    for seq in [104u64, 106, 50, 51] {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    drop(file);

    let (tail, full) = both_reads(&path, 50);
    assert_eq!(
        tail.iter().map(|record| record.seq).collect::<Vec<_>>(),
        [51, 104, 106]
    );
    assert_eq!(tail, full);
    fs::remove_dir_all(dir).unwrap();
}

/// A crash left a reused-seq chain: the log runs to 20, then seqs 10 and 11
/// are written again. With the cursor inside the reused range, the cursor
/// read must fail closed into the same seq-intruder salvage the full read
/// takes, and return the same records. The backward read alone returned the
/// intruder 11 and silently dropped 13, 14, 16, 17, 19 and 20.
#[tokio::test]
async fn a_reused_seq_chain_gets_the_same_salvage_as_the_full_read() {
    async fn with_intruders(label: &str) -> (PathBuf, Arc<SessionPersistence>, String) {
        let (root, persistence, sid) = session(label, 20).await;
        let path = log_path(&persistence, &sid, MESSAGES_FILE);
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        for seq in [10u64, 11] {
            let intruder = record(&sid, seq, "message_chunk", json!({"intruder": true}));
            writeln!(file, "{}", serde_json::to_string(&intruder).unwrap()).unwrap();
        }
        (root, persistence, sid)
    }
    fn shape(records: &[PersistedEventRecord]) -> Vec<(u64, String, Value)> {
        records
            .iter()
            .map(|record| (record.seq, record.type_.clone(), record.payload.clone()))
            .collect()
    }
    fn quarantined(persistence: &SessionPersistence, sid: &str) -> bool {
        let dir = log_path(persistence, sid, MESSAGES_FILE);
        let dir = dir.parent().unwrap();
        fs::read_dir(dir).unwrap().flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(&format!("{MESSAGES_FILE}.corrupt-"))
        })
    }

    let (full_root, full_persistence, full_sid) = with_intruders("reused-full").await;
    let full = full_persistence.replay_after(&full_sid, 0).unwrap();
    assert!(quarantined(&full_persistence, &full_sid));
    let expected: Vec<PersistedEventRecord> =
        full.into_iter().filter(|record| record.seq > 10).collect();
    assert_eq!(
        expected.iter().map(|record| record.seq).collect::<Vec<_>>(),
        (11..=20).collect::<Vec<_>>()
    );

    let (root, persistence, sid) = with_intruders("reused-cursor").await;
    let tail = persistence.replay_after(&sid, 10).unwrap();
    assert!(
        quarantined(&persistence, &sid),
        "the cursor read must salvage too"
    );
    assert_eq!(shape(&tail), shape(&expected));
    // The salvage replaced the log; the next read is still exact.
    assert_eq!(
        shape(&persistence.replay_after(&sid, 10).unwrap()),
        shape(&expected)
    );

    fs::remove_dir_all(full_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}
