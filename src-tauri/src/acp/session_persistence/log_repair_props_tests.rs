//! Property tests for damaged session logs, from 1f7e2d6d5 (#1209) (#3012).

use std::collections::BTreeSet;

use proptest::prelude::*;
use serde_json::json;

use super::*;

const CHAT: &str = "session-1";

/// One line of a log.
#[derive(Clone, Debug)]
enum Line {
    /// A record whose number is so much above the highest one before it.
    Next(u64),
    /// A record that takes an old number again, as after a crash (0 is no number).
    Old(prop::sample::Index),
    Blank,
    /// A record of another chat, or of another version.
    Foreign(bool),
    Garbage(Vec<u8>),
}

fn a_line() -> impl Strategy<Value = Line> {
    prop_oneof![
        24 => prop_oneof![4 => 1u64..4, 1 => 4u64..40].prop_map(Line::Next),
        4 => any::<prop::sample::Index>().prop_map(Line::Old),
        2 => Just(Line::Blank),
        1 => any::<bool>().prop_map(Line::Foreign),
        1 => garbage().prop_map(Line::Garbage),
    ]
}

fn garbage() -> impl Strategy<Value = Vec<u8>> {
    prop::sample::select(vec![
        &b"{"[..],
        b" ",
        b"\r",
        b"\t ",
        b"null",
        b"{}",
        b"\xff\xfe",
        b"\0\0\0",
    ])
    .prop_map(<[u8]>::to_vec)
}

/// The end of a log.
#[derive(Clone, Debug)]
enum End {
    Whole,
    /// Without the last newline.
    Bare,
    /// With a part of a record after it.
    Torn(Vec<u8>),
}

fn an_end() -> impl Strategy<Value = End> {
    prop_oneof![3 => Just(End::Whole), 1 => Just(End::Bare), 1 => garbage().prop_map(End::Torn)]
}

/// What a log is made of, and what should be left of it.
#[derive(Debug, Default)]
struct Log {
    bytes: Vec<u8>,
    /// The bytes of the records that stay, with the blank lines.
    kept: Vec<u8>,
    /// The numbers of the records that stay.
    seqs: Vec<u64>,
    /// The numbers of all records.
    all: Vec<u64>,
    /// Its end is cut off.
    torn: bool,
    /// The bytes that have to go.
    removed: Vec<u8>,
    /// It has a line that nobody may drop.
    beyond: bool,
}

/// `at` tells two records with one number apart.
fn record(at: usize, seq: u64, type_: &str, chat: &str, version: u32) -> Vec<u8> {
    let record = PersistedEventRecord {
        schema_version: version,
        session_id: chat.to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_000 + at as u64,
        payload: json!({ "sessionId": chat, "toolCallId": format!("call-{seq}") }),
    };
    serde_json::to_vec(&record).expect("a record")
}

fn a_log(type_: &str, lines: &[Line], end: &End) -> Log {
    let mut log = Log::default();
    let mut highest = 0;
    for (at, line) in lines.iter().enumerate() {
        let (mut bytes, seq) = match line {
            Line::Next(gap) => (
                record(at, highest + gap, type_, CHAT, SESSION_SCHEMA_VERSION),
                Some(highest + gap),
            ),
            Line::Old(which) => {
                let seq = which.index(usize::try_from(highest).expect("small") + 1) as u64;
                (
                    record(at, seq, type_, CHAT, SESSION_SCHEMA_VERSION),
                    Some(seq),
                )
            }
            Line::Blank => (Vec::new(), None),
            Line::Foreign(chat) => {
                let (chat, version) = if *chat {
                    ("session-2", SESSION_SCHEMA_VERSION)
                } else {
                    (CHAT, SESSION_SCHEMA_VERSION + 1)
                };
                (record(at, highest + 1, type_, chat, version), None)
            }
            Line::Garbage(bytes) => (bytes.clone(), None),
        };
        let bare = at + 1 == lines.len() && matches!(end, End::Bare);
        if !bare {
            bytes.push(b'\n');
        }
        log.bytes.extend_from_slice(&bytes);
        log.all.extend(seq);
        match (line, seq) {
            (_, Some(seq)) if seq > highest => {
                highest = seq;
                log.seqs.push(seq);
                log.kept.extend_from_slice(&bytes);
            }
            // A last line that is cut off is no record yet.
            (Line::Garbage(_), _) if bare => {
                log.torn = true;
                log.removed.extend_from_slice(&bytes);
            }
            (_, Some(_)) => log.removed.extend_from_slice(&bytes),
            (Line::Blank, _) => log.kept.extend_from_slice(&bytes),
            _ => log.beyond = true,
        }
    }
    if let End::Torn(part) = end {
        log.bytes.extend_from_slice(part);
        log.removed.extend_from_slice(part);
        log.torn = true;
    }
    if !log.removed.is_empty() && !log.kept.is_empty() && !log.kept.ends_with(b"\n") {
        log.kept.push(b'\n');
    }
    log
}

fn logs() -> impl Strategy<Value = (Vec<Line>, End, Vec<Line>, End)> {
    let lines = || prop::collection::vec(a_line(), 0..8);
    (lines(), an_end(), lines(), an_end())
}

/// What was moved away from the log.
fn backups(dir: &Path, log: &str) -> Vec<u8> {
    let files = fs::read_dir(dir)
        .expect("the folder")
        .map(|file| file.expect("a file").path());
    let of_log = |path: &PathBuf| {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        name.starts_with(&format!("{log}.corrupt-"))
    };
    files
        .filter(of_log)
        .flat_map(|path| fs::read(path).expect("a backup"))
        .collect()
}

fn seqs(records: &[PersistedEventRecord]) -> Vec<u64> {
    records.iter().map(|record| record.seq).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]

    /// A read of a chat whose logs took old numbers again gives each number once, the first
    /// record that had it. The others are moved away, and nothing else of the logs changes. Logs that
    /// have each number once are left alone, in any order. When a
    /// line isn't ours to drop, or both logs have a number, the read fails and nothing changes. In
    /// either case the next read is the same, and one of repaired logs is right again.
    #[test]
    fn a_damaged_log_loses_only_what_took_an_old_number((messages, end, tools, tools_end) in logs()) {
        let logs = [
            (MESSAGES_FILE, a_log("message_chunk", &messages, &end)),
            (TOOL_CALLS_FILE, a_log("tool_call", &tools, &tools_end)),
        ];
        let kept: BTreeSet<u64> = logs.iter().flat_map(|(_, log)| log.seqs.clone()).collect();
        let shared = kept.len() < logs.iter().map(|(_, log)| log.seqs.len()).sum();
        let beyond = shared || logs.iter().any(|(_, log)| log.beyond);
        // Records that only stand in another order are right as they are.
        let all: Vec<u64> = logs.iter().flat_map(|(_, log)| log.all.clone()).collect();
        let every: BTreeSet<u64> = all.iter().copied().collect();
        let right = !beyond
            && !every.contains(&0)
            && every.len() == all.len()
            && !logs.iter().any(|(_, log)| log.torn);
        let kept: Vec<u64> = if right { every } else { kept }.into_iter().collect();

        let root = tempfile::tempdir().expect("a folder");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        runtime.block_on(async {
            let host = SessionPersistence::open(root.path().join("store")).await.expect("a host");
            let registration = SessionRegistration {
                session_id: CHAT.to_string(),
                stable_agent_namespace: Some("config:one".to_string()),
                runtime_agent_id: Some("runtime-1".to_string()),
                project_id: Some("project-1".to_string()),
                cwd: root.path().to_path_buf(),
                ..Default::default()
            };
            host.register_session(registration).await.expect("a chat");
            let dir = root.path().join("store").join(host.metadata(CHAT).expect("the chat").storage_key);
            for (name, log) in &logs {
                fs::write(dir.join(name), &log.bytes).expect("the log");
            }
            for when in ["at first", "again"] {
                let read = host.replay_after(CHAT, 0);
                if beyond {
                    prop_assert!(matches!(read, Err(SessionPersistenceError::CorruptSession)), "{}: {:?}", when, read.map(|read| seqs(&read)));
                } else {
                    prop_assert_eq!(seqs(&read.expect("it is repaired")), &kept[..], "{}", when);
                }
                for (name, log) in &logs {
                    let repaired = !beyond && !right && !log.removed.is_empty();
                    let (left, moved) = if repaired { (&log.kept, &log.removed[..]) } else { (&log.bytes, &[][..]) };
                    prop_assert_eq!(&fs::read(dir.join(name)).expect("the log"), left, "{} {}", name, when);
                    prop_assert_eq!(backups(&dir, name), moved, "what is moved away from {} {}", name, when);
                }
            }
            // A log that can't be repaired is not searched again and again.
            prop_assert_eq!(host.logs_known_unsalvageable(CHAT), beyond);
            if !beyond && !right {
                let chat = host.metadata(CHAT).expect("the chat");
                prop_assert_eq!(chat.last_seq, kept.last().copied().unwrap_or(0), "where the chat goes on");
            }
            if beyond {
                // It is changed to one that can be repaired.
                let lines = [1, 2, 1].map(|seq| [record(0, seq, "message_chunk", CHAT, SESSION_SCHEMA_VERSION), b"\n".to_vec()].concat());
                let messages = dir.join(MESSAGES_FILE);
                fs::write(&messages, lines.concat()).expect("the log");
                fs::write(dir.join(TOOL_CALLS_FILE), b"").expect("the log");
                // Logs of one length, written within one tick of the clock, count as unchanged.
                let later = SystemTime::now() + std::time::Duration::from_secs(2);
                fs::File::options().write(true).open(&messages).and_then(|log| log.set_modified(later)).expect("its time");
                prop_assert_eq!(seqs(&host.replay_after(CHAT, 0).expect("it is repaired")), [1, 2]);
            }
            host.shutdown().await.expect("it ends");
            Ok(())
        })?;
    }
}

/// A line that may be a record: one with a field that is missing, of another type or there twice,
/// or with something around it.
fn an_odd_line() -> impl Strategy<Value = Vec<u8>> {
    let fields = vec![
        "schemaVersion",
        "sessionId",
        "seq",
        "type",
        "recordedAt",
        "payload",
    ];
    let values = vec![
        json!(null),
        json!(0),
        json!(1),
        json!(-1),
        json!(1.0),
        json!(1.5),
        json!(1e3),
        json!(u64::MAX),
        json!(18446744073709551616.0),
        json!("1"),
        json!(""),
        json!(CHAT),
        json!(true),
        json!([]),
        json!({}),
        json!([1, CHAT]),
        json!({ "a": null }),
    ];
    let change = prop_oneof![
        Just(None),
        (
            prop::sample::select(fields),
            prop::option::of(prop::sample::select(values)),
            any::<bool>()
        )
            .prop_map(Some),
    ];
    let around = prop::sample::select(vec!["", " ", "\t", "\r", "x", "{}", ",", "\u{feff}", "\0"]);
    (change, around.clone(), around, prop::bool::weighted(0.8)).prop_map(
        |(change, before, after, plain)| {
            let line = String::from_utf8(record(0, 7, "user_prompt", CHAT, SESSION_SCHEMA_VERSION))
                .expect("text");
            let line = match change {
                None => line,
                Some((field, Some(value), true)) => {
                    line.replacen('{', &format!("{{{}:{value},", json!(field)), 1)
                }
                Some((field, value, _)) => {
                    let mut fields: serde_json::Map<String, Value> =
                        serde_json::from_str(&line).expect("an object");
                    match value {
                        Some(value) => drop(fields.insert(field.to_string(), value)),
                        None => drop(fields.remove(field)),
                    }
                    Value::Object(fields).to_string()
                }
            };
            if plain {
                line
            } else {
                format!("{before}{line}{after}")
            }
            .into_bytes()
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// The quick look at a line takes the same lines for records of the chat as a full read does.
    /// So the check of a log's first record at the start never passes one that the reads refuse.
    #[test]
    fn a_quick_look_at_a_line_agrees_with_a_full_read(line in prop_oneof![4 => an_odd_line(), 1 => garbage()]) {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("log.jsonl");
        fs::write(&path, [&b"\n\n"[..], &line, b"\n"].concat()).expect("a log");
        let read = load_jsonl(&path, CHAT, false);
        let text = String::from_utf8_lossy(&line).into_owned();
        prop_assert_eq!(probe_record(&line, CHAT).map(|probe| probe.seq), read.as_ref().ok().map(|read| read[0].seq), "{}", text);
        prop_assert_eq!(jsonl_first_record_is_valid(&path, CHAT), read.is_ok(), "{}", text);
    }
}
