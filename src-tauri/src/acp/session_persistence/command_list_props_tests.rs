//! Property test for reading the newest slash-command list from a log (#3012, P1.3y), from
//! 8d3577f14 (#1237): after a host restart a tail payload whose window starts after the last
//! `commands_update` must still carry that list, so `newest_command_list` scans
//! `messages.jsonl` backward for it.
//!
//! A log is generated as lines: this session's records of several types, `commands_update`
//! records with and without `availableCommands`, decoys (another session's or another
//! schema's `commands_update`, and records whose payload nests `"type":"commands_update"`),
//! text long enough to span the scan's 16 KiB first block, and maybe a torn last line. The
//! oracle is the documented rule: the newest whole `commands_update` line of this session and
//! schema decides, read with `CommandList::of_record` (`None` when it carries no list).

use std::fs;

use proptest::prelude::*;
use serde_json::{json, Value};

use super::jsonl::newest_command_list;
use super::{PersistedEventRecord, SESSION_SCHEMA_VERSION};
use crate::acp::session_payload::CommandList;

const SESSION: &str = "sess-command-list";

#[derive(Clone, Debug)]
enum Line {
    /// A `commands_update` of this session, with a list of `n` commands, or none.
    Commands(Option<usize>),
    /// A record of another type, with text of this length.
    Other(usize),
    /// Another session's `commands_update`.
    ForeignSession,
    /// A `commands_update` written under another schema version.
    ForeignSchema,
    /// A chunk whose payload nests `{"type": "commands_update"}`: the needle matches it.
    Nested,
}

fn text_len() -> impl Strategy<Value = usize> {
    prop_oneof![8 => 0usize..64, 1 => 15_000usize..40_000]
}

fn line() -> impl Strategy<Value = Line> {
    prop_oneof![
        3 => proptest::option::weighted(0.85, 0usize..4).prop_map(Line::Commands),
        5 => text_len().prop_map(Line::Other),
        1 => Just(Line::ForeignSession),
        1 => Just(Line::ForeignSchema),
        1 => Just(Line::Nested),
    ]
}

fn record(
    session: &str,
    schema: u32,
    seq: u64,
    kind: &str,
    payload: Value,
) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: schema,
        session_id: session.to_owned(),
        seq,
        type_: kind.to_owned(),
        recorded_at: 0,
        payload,
    }
}

fn commands(n: usize, seq: u64) -> Value {
    Value::Array(
        (0..n)
            .map(|i| json!({ "name": format!("cmd-{seq}-{i}"), "description": "d" }))
            .collect(),
    )
}

/// The record each line writes, and whether it counts for the oracle.
fn encode(line: &Line, seq: u64) -> (PersistedEventRecord, bool) {
    match line {
        Line::Commands(Some(n)) => (
            record(
                SESSION,
                SESSION_SCHEMA_VERSION,
                seq,
                "commands_update",
                json!({ "availableCommands": commands(*n, seq) }),
            ),
            true,
        ),
        Line::Commands(None) => (
            record(
                SESSION,
                SESSION_SCHEMA_VERSION,
                seq,
                "commands_update",
                json!({}),
            ),
            true,
        ),
        Line::Other(len) => (
            record(
                SESSION,
                SESSION_SCHEMA_VERSION,
                seq,
                "agent_message_chunk",
                json!({ "text": "x".repeat(*len) }),
            ),
            true,
        ),
        Line::ForeignSession => (
            record(
                "another-session",
                SESSION_SCHEMA_VERSION,
                seq,
                "commands_update",
                json!({ "availableCommands": commands(1, seq) }),
            ),
            false,
        ),
        Line::ForeignSchema => (
            record(
                SESSION,
                SESSION_SCHEMA_VERSION + 1,
                seq,
                "commands_update",
                json!({ "availableCommands": commands(1, seq) }),
            ),
            false,
        ),
        Line::Nested => (
            record(
                SESSION,
                SESSION_SCHEMA_VERSION,
                seq,
                "agent_message_chunk",
                json!({ "type": "commands_update", "availableCommands": commands(2, seq) }),
            ),
            true,
        ),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn the_backward_scan_finds_the_newest_command_list(
        lines in proptest::collection::vec(line(), 0..14),
        torn in proptest::option::of((line(), any::<bool>())),
        blank_lines in any::<bool>(),
    ) {
        let mut bytes = Vec::new();
        let mut counted: Vec<PersistedEventRecord> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let (record, counts) = encode(line, i as u64 + 1);
            bytes.extend(serde_json::to_vec(&record).expect("json"));
            bytes.push(b'\n');
            if blank_lines && i % 3 == 0 {
                // Empty lines are skipped by the scan.
                bytes.push(b'\n');
            }
            if counts {
                counted.push(record);
            }
        }
        if let Some((line, whole)) = &torn {
            // A last line without `\n` never counts, even a whole, valid list.
            let (record, _) = encode(line, lines.len() as u64 + 1);
            let json = serde_json::to_vec(&record).expect("json");
            let keep = if *whole { json.len() } else { json.len() - 1 };
            bytes.extend(&json[..keep]);
        }
        let expected = counted.iter().rev().find(|r| r.type_ == "commands_update").and_then(CommandList::of_record);

        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("messages.jsonl");
        fs::write(&path, &bytes).expect("the log");
        let found = newest_command_list(&path, SESSION).expect("the scan reads the log");
        prop_assert_eq!(found, expected, "{} lines, torn {:?}", lines.len(), torn);
    }
}

/// A missing log has no list, rather than an error.
#[test]
fn a_missing_log_has_no_command_list() {
    let dir = tempfile::tempdir().expect("a temp dir");
    assert_eq!(
        newest_command_list(&dir.path().join("messages.jsonl"), SESSION).expect("no error"),
        None
    );
}
