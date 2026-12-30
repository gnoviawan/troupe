//! Property tests for crash-torn session logs, one per past fix (#3012, P1.4d).
//!
//! A log is a run of records, one JSON object per line. A crash can stop a write at any
//! byte, so each case writes a valid log, cuts it at an arbitrary byte, and checks that
//! exactly the records written in full come back. Every record ends in `}`, so a cut record
//! is never valid JSON, and the expected set follows from the cut offset alone.

use std::fs;

use proptest::prelude::*;
use serde_json::json;

use super::jsonl::{load_jsonl, repair_jsonl_torn_tail};
use super::{PersistedEventRecord, SESSION_SCHEMA_VERSION};

const SESSION: &str = "sess-torn";

/// Payload text lengths: mostly short, sometimes past the 64 KiB repair scan block.
fn text_len() -> impl Strategy<Value = usize> {
    prop_oneof![8 => 0usize..64, 1 => 65_000usize..140_000]
}

fn records() -> impl Strategy<Value = Vec<PersistedEventRecord>> {
    proptest::collection::vec(text_len(), 1..6).prop_map(|lens| {
        lens.into_iter()
            .enumerate()
            .map(|(i, len)| PersistedEventRecord {
                schema_version: SESSION_SCHEMA_VERSION,
                session_id: SESSION.to_string(),
                seq: i as u64 + 1,
                type_: "message_chunk".to_string(),
                recorded_at: 1_000 + i as u64,
                payload: json!({ "text": "x".repeat(len) }),
            })
            .collect()
    })
}

/// The log bytes and, per record, the offset where its JSON ends (before its newline).
fn encode(records: &[PersistedEventRecord]) -> (Vec<u8>, Vec<usize>) {
    let mut bytes = Vec::new();
    let mut ends = Vec::new();
    for record in records {
        bytes.extend_from_slice(&serde_json::to_vec(record).unwrap());
        ends.push(bytes.len());
        bytes.push(b'\n');
    }
    (bytes, ends)
}

/// A log cut at an arbitrary byte: anywhere, or exactly where a record's JSON ends (the
/// record is whole but its newline never made it to disk).
fn torn_log() -> impl Strategy<Value = (Vec<PersistedEventRecord>, Vec<u8>, usize)> {
    records().prop_flat_map(|records| {
        let (bytes, ends) = encode(&records);
        let len = bytes.len();
        let cut = prop_oneof![0..=len, proptest::sample::select(ends)];
        (Just(records), Just(bytes), cut)
    })
}

fn survivors(
    records: &[PersistedEventRecord],
    ends: &[usize],
    cut: usize,
) -> Vec<PersistedEventRecord> {
    records
        .iter()
        .zip(ends)
        .filter(|(_, end)| **end <= cut)
        .map(|(r, _)| r.clone())
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// From 993a8aace (#809): a crash mid-append used to leave a log every later read
    /// refused (`CorruptSession`), so the chat could never be resumed. Loading with repair
    /// on returns exactly the records written in full and drops only the torn tail.
    #[test]
    fn loading_a_torn_log_returns_every_record_written_in_full((records, bytes, cut) in torn_log()) {
        let (_, ends) = encode(&records);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.jsonl");
        fs::write(&path, &bytes[..cut]).unwrap();
        let loaded = load_jsonl(&path, SESSION, true);
        prop_assert!(loaded.is_ok(), "cut at {} of {}: {:?}", cut, bytes.len(), loaded.err());
        prop_assert_eq!(loaded.unwrap(), survivors(&records, &ends, cut));
    }

    /// From a35363823 (#1076): repairing the tail keeps a final record that is whole but
    /// lacks its newline, however long it is, and terminates it so the next append starts
    /// on a fresh line. The repair used to read a fixed window, so a final record longer than
    /// the window looked torn and was cut away.
    #[test]
    fn repairing_a_torn_tail_keeps_every_whole_record((records, bytes, cut) in torn_log()) {
        let (_, ends) = encode(&records);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.jsonl");
        fs::write(&path, &bytes[..cut]).unwrap();
        let kept_seq = repair_jsonl_torn_tail(&path);
        let expected = survivors(&records, &ends, cut);
        // `Some(seq)` exactly when the cut fell where a record's JSON ends.
        let whole_but_unterminated = ends.iter().position(|end| *end == cut);
        prop_assert_eq!(kept_seq, whole_but_unterminated.map(|i| records[i].seq));
        let repaired = fs::read(&path).unwrap();
        prop_assert!(repaired.is_empty() || repaired.ends_with(b"\n"), "the log doesn't end on a line boundary");
        let loaded = load_jsonl(&path, SESSION, false);
        prop_assert!(loaded.is_ok(), "cut at {}: {:?}", cut, loaded.err());
        prop_assert_eq!(loaded.unwrap(), expected);
    }
}
