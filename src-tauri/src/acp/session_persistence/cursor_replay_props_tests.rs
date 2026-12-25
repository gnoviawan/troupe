//! The short cursor read finds what the full read finds, whatever happened to the log (gh-2915,
//! gh-2938).

use std::io::Write;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::cursor_replay::{forget_order_verdict, load_jsonl_after, note_append};
use super::*;

type Checked = std::result::Result<(), TestCaseError>;

const SESSION: &str = "cursor-props";

/// What happens to a session's log. A seq is given as the step up from the highest one so far, or
/// as one that was used before.
#[derive(Debug, Clone)]
enum Step {
    /// The writer appends a record, which also updates the cached verdict.
    Write {
        seq: Seq,
        size: usize,
    },
    /// A record another process appended.
    Append {
        seq: Seq,
        size: usize,
    },
    /// A line that is no record of this session: broken, or of another one.
    BadLine {
        foreign: bool,
    },
    EmptyLine,
    /// A crash cuts the last write short: before the newline, or inside the record.
    Crash {
        seq: Seq,
        whole: bool,
    },
    /// Another log takes its place, as after a salvage: only the good records, in order or not.
    Rewrite {
        ordered: bool,
    },
    Restart,
    /// A client that has everything up to a part of the highest seq reconnects.
    Reconnect(prop::sample::Index),
}

#[derive(Debug, Clone, Copy)]
enum Seq {
    Next(u64),
    Used(u64),
}

fn step() -> impl Strategy<Value = Step> {
    let seq = |next| {
        prop_oneof![
            next => (1..4u64).prop_map(Seq::Next),
            1 => (0..6u64).prop_map(Seq::Used),
        ]
    };
    // Around the first block of the backward read, 16 KiB.
    let size = || prop_oneof![8 => 0..40usize, 1 => 6_000..40_000usize];
    prop_oneof![
        8 => (seq(12), size()).prop_map(|(seq, size)| Step::Write { seq, size }),
        4 => (seq(12), size()).prop_map(|(seq, size)| Step::Append { seq, size }),
        1 => any::<bool>().prop_map(|foreign| Step::BadLine { foreign }),
        1 => Just(Step::EmptyLine),
        2 => (seq(1), any::<bool>()).prop_map(|(seq, whole)| Step::Crash { seq, whole }),
        1 => any::<bool>().prop_map(|ordered| Step::Rewrite { ordered }),
        1 => Just(Step::Restart),
        6 => any::<prop::sample::Index>().prop_map(Step::Reconnect),
    ]
}

fn line(session: &str, seq: u64, size: usize) -> Vec<u8> {
    let record = PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: session.to_owned(),
        seq,
        type_: "message_chunk".to_owned(),
        recorded_at: 1,
        payload: serde_json::json!({ "text": "x".repeat(size) }),
    };
    serde_json::to_vec(&record).expect("a record")
}

struct Log {
    path: PathBuf,
    highest: u64,
    replaced: usize,
}

impl Log {
    fn seq(&mut self, seq: Seq) -> u64 {
        let seq = match seq {
            Seq::Next(step) => self.highest + step,
            Seq::Used(back) => self.highest.saturating_sub(back).max(1),
        };
        self.highest = self.highest.max(seq);
        seq
    }

    fn append(&self, bytes: &[u8]) -> fs::File {
        let file = fs::OpenOptions::new().append(true).open(&self.path);
        let mut file = file.expect("the log");
        file.write_all(bytes).expect("an append");
        file
    }

    /// The writer's repair before it appends: end a whole last record, cut a broken one off.
    fn repair(&self) {
        let bytes = fs::read(&self.path).expect("the log");
        let whole = bytes.iter().rposition(|byte| *byte == b'\n');
        let whole = whole.map_or(0, |newline| newline + 1);
        if whole == bytes.len() {
            return;
        }
        if serde_json::from_slice::<PersistedEventRecord>(&bytes[whole..]).is_ok() {
            self.append(b"\n");
        } else {
            let file = fs::OpenOptions::new().write(true).open(&self.path);
            let file = file.expect("the log");
            file.set_len(whole as u64).expect("a shorter log");
        }
    }

    fn apply(&mut self, step: &Step) -> Checked {
        match step {
            Step::Write { seq, size } => {
                self.repair();
                let seq = self.seq(*seq);
                let bytes = [line(SESSION, seq, *size), b"\n".to_vec()].concat();
                let start = fs::metadata(&self.path).expect("the log").len();
                let file = self.append(&bytes);
                let metadata = file.metadata().expect("the log");
                let end = start + bytes.len() as u64;
                note_append(&self.path, &file, &metadata, start, end, seq);
            }
            Step::Append { seq, size } => {
                self.repair();
                let seq = self.seq(*seq);
                self.append(&[line(SESSION, seq, *size), b"\n".to_vec()].concat());
            }
            Step::BadLine { foreign } => {
                self.repair();
                if *foreign {
                    let seq = self.seq(Seq::Next(1));
                    self.append(&[line("another", seq, 0), b"\n".to_vec()].concat());
                } else {
                    self.append(b"{\"seq\":\n");
                }
            }
            Step::EmptyLine => {
                self.repair();
                self.append(b"\n");
            }
            Step::Crash { seq, whole } => {
                self.repair();
                let seq = self.seq(*seq);
                let bytes = line(SESSION, seq, 10);
                let kept = if *whole { bytes.len() } else { bytes.len() / 2 };
                self.append(&bytes[..kept]);
                self.check_all()?;
            }
            Step::Rewrite { ordered } => {
                let bytes = fs::read(&self.path).expect("the log");
                let records = bytes
                    .split(|byte| *byte == b'\n')
                    .filter_map(|line| serde_json::from_slice::<PersistedEventRecord>(line).ok())
                    .filter(|record| record.session_id == SESSION);
                let mut good: Vec<_> = records.collect();
                good.sort_by_key(|record| record.seq);
                good.dedup_by_key(|record| record.seq);
                if !ordered {
                    good.reverse();
                }
                let mut bytes = Vec::new();
                for record in good {
                    serde_json::to_writer(&mut bytes, &record).expect("a record");
                    bytes.push(b'\n');
                }
                let new = self.path.with_extension("new");
                fs::write(&new, bytes).expect("a new log");
                // The old file stays, or the next one could get its identity.
                self.replaced += 1;
                let old = self.path.with_extension(self.replaced.to_string());
                fs::rename(&self.path, old).expect("the old log aside");
                fs::rename(&new, &self.path).expect("the new log in place");
            }
            Step::Restart => forget_order_verdict(&self.path),
            Step::Reconnect(index) => {
                let cursor = 1 + index.index(self.highest as usize + 1) as u64;
                self.check(cursor)?;
            }
        }
        Ok(())
    }

    /// The records after `cursor` as they were read, if they are valid the way `replay_after`
    /// checks them.
    fn finish(
        records: Result<Vec<PersistedEventRecord>>,
        cursor: u64,
    ) -> Option<Vec<PersistedEventRecord>> {
        let mut records = records.ok()?;
        validate_and_sort(&mut records.clone()).ok()?;
        records.retain(|record| record.seq > cursor);
        Some(records)
    }

    fn check_all(&self) -> Checked {
        (1..=self.highest + 1).try_for_each(|cursor| self.check(cursor))
    }

    fn check(&self, cursor: u64) -> Checked {
        let short = Self::finish(load_jsonl_after(&self.path, SESSION, cursor), cursor);
        let full = Self::finish(load_jsonl(&self.path, SESSION, false), cursor);
        if full.is_none() && short.is_some() {
            // The one difference: another session's line further back than the short read goes.
            let bytes = fs::read(&self.path).expect("the log");
            let lines = bytes.split(|byte| *byte == b'\n');
            let records: Vec<PersistedEventRecord> = lines
                .filter(|line| !line.is_empty())
                .map(|line| serde_json::from_slice(line).expect("a broken line was accepted"))
                .collect();
            let foreign = records
                .iter()
                .rposition(|record| record.session_id != SESSION);
            let after = &records[foreign.expect("no line is another session's") + 1..];
            prop_assert!(after.iter().any(|record| record.seq <= cursor), "{after:?}");
            let missed = after.iter().filter(|record| record.seq > cursor);
            prop_assert_eq!(short, Some(missed.cloned().collect()), "cursor {}", cursor);
            return Ok(());
        }
        prop_assert_eq!(short, full, "cursor {}", cursor);
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// However the log came to be, and whatever this process remembers about it, a client that
    /// reconnects gets every event after its cursor once, or the error the full read gives. Only
    /// another session's line further back than the short read goes is no error for it.
    #[test]
    fn a_reconnect_gets_what_the_full_read_finds(steps in prop::collection::vec(step(), 1..24)) {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("log.jsonl");
        fs::write(&path, "").expect("an empty log");
        let mut log = Log { path, highest: 0, replaced: 0 };
        for step in &steps {
            log.apply(step)?;
        }
        log.check_all()?;
        forget_order_verdict(&log.path);
    }
}
