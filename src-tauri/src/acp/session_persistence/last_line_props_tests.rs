//! Property test for the last-line seq probe, from ef2963c4c (#1313) (#3012, P1.4f).
//!
//! `last_line_seq` reads a log backward to find its last record without parsing the rest.
//! Its answer follows from how the log was written: the last non-empty line's seq when that
//! line is a record of this session, newline or not, and nothing otherwise.

use std::fs;

use proptest::prelude::*;
use serde_json::json;

use super::jsonl::last_line_seq;
use super::{PersistedEventRecord, SESSION_SCHEMA_VERSION};

const SESSION: &str = "sess-last-line";

/// Text lengths: mostly short, sometimes past the 4 MiB cap the old probe gave up at.
fn text_len() -> impl Strategy<Value = usize> {
    prop_oneof![5 => 0usize..64, 2 => 4_200_000usize..4_300_000]
}

/// Log bytes whose debug form is their size, not their content: a failing case holds a
/// line of over 4 MiB, and printing it would bury the report.
#[derive(Clone)]
struct LogBytes(Vec<u8>);

impl std::fmt::Debug for LogBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lines = self.0.iter().filter(|b| **b == b'\n').count();
        write!(
            f,
            "LogBytes({} bytes, {} newlines, ends with newline: {})",
            self.0.len(),
            lines,
            self.0.ends_with(b"\n")
        )
    }
}

#[derive(Clone, Debug)]
enum Last {
    /// A record of this session.
    Ours,
    /// A record of another session (a stray line).
    Theirs,
    /// A torn line that isn't JSON.
    Torn,
}

fn log() -> impl Strategy<Value = (LogBytes, Option<u64>)> {
    (
        proptest::collection::vec(text_len(), 0..3),
        text_len(),
        prop_oneof![3 => Just(Last::Ours), 1 => Just(Last::Theirs), 1 => Just(Last::Torn)],
        any::<bool>(),
        0usize..3,
    )
        .prop_map(|(before, last_len, last, terminated, blank_lines)| {
            let line = |seq: u64, session: &str, len: usize| {
                serde_json::to_vec(&PersistedEventRecord {
                    schema_version: SESSION_SCHEMA_VERSION,
                    session_id: session.to_string(),
                    seq,
                    type_: "message_chunk".to_string(),
                    recorded_at: seq,
                    payload: json!({ "text": "x".repeat(len) }),
                })
                .unwrap()
            };
            let mut bytes = Vec::new();
            for (i, len) in before.iter().enumerate() {
                bytes.extend_from_slice(&line(i as u64 + 1, SESSION, *len));
                bytes.push(b'\n');
            }
            let seq = before.len() as u64 + 1;
            let (last_line, expected) = match last {
                Last::Ours => (line(seq, SESSION, last_len), Some(seq)),
                Last::Theirs => (line(seq, "another-session", last_len), None),
                Last::Torn => {
                    let mut torn = line(seq, SESSION, last_len);
                    torn.truncate(torn.len() / 2);
                    (torn, None)
                }
            };
            bytes.extend_from_slice(&last_line);
            // Only a terminated line can be followed by blank lines.
            if terminated {
                bytes.push(b'\n');
                bytes.extend(std::iter::repeat_n(b'\n', blank_lines));
            }
            (LogBytes(bytes), expected)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// From ef2963c4c (#1313): the probe gave up on a tail line longer than 4 MiB, so a
    /// stale `last_seq` survived a crash and the interrupted marker reused a seq. The probe
    /// must find the last record's seq however long its line is.
    #[test]
    fn the_probe_finds_the_last_records_seq_at_any_length((bytes, expected) in log()) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.jsonl");
        let bytes = &bytes.0;
        fs::write(&path, bytes).unwrap();
        let mut file = fs::File::open(&path).unwrap();
        let found = last_line_seq(&mut file, bytes.len() as u64, SESSION).unwrap();
        prop_assert_eq!(found, expected, "log of {} bytes", bytes.len());
    }
}
