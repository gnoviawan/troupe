use std::fs;
use std::io::Write as _;

use chrono::TimeZone as _;

use super::*;

struct Fixture {
    root: tempfile::TempDir,
    reader: TokenUsageReader,
}

impl Fixture {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            reader: TokenUsageReader::default(),
        }
    }

    fn roots(&self) -> Vec<TranscriptRoot> {
        [
            (TranscriptAgent::Claude, "claude"),
            (TranscriptAgent::Codex, "codex"),
        ]
        .map(|(agent, dir)| TranscriptRoot {
            agent,
            dir: self.root.path().join(dir),
        })
        .to_vec()
    }

    fn write(&self, path: &str, lines: &[String]) -> PathBuf {
        let path = self.root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, lines.concat()).unwrap();
        path
    }

    fn read(&self, days: u32) -> TokenUsageHistory {
        self.read_in(days, 0)
    }

    fn read_in(&self, days: u32, offset_minutes: i32) -> TokenUsageHistory {
        // Files are written now, so "now" is now and the lines say when.
        let offset = FixedOffset::east_opt(offset_minutes * 60).unwrap();
        self.reader.read(&self.roots(), days, offset, now())
    }
}

/// Noon today, so a fixture a few hours away stays on the day it means.
fn now() -> DateTime<Utc> {
    let day = Utc::now().date_naive().and_hms_opt(12, 0, 0).unwrap();
    Utc.from_utc_datetime(&day)
}

fn hours_ago(hours: i64) -> String {
    (now() - TimeDelta::hours(hours)).to_rfc3339()
}

fn claude(id: &str, model: &str, at: &str, output: u64) -> String {
    let line = serde_json::json!({
        "type": "assistant", "timestamp": at, "requestId": format!("req-{id}"),
        "message": { "id": id, "model": model, "content": [{ "type": "text", "text": "secret" }],
            "usage": { "input_tokens": 10, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 5, "output_tokens": output } }
    });
    format!("{line}\n")
}

fn codex(kind: &str, at: &str, payload: serde_json::Value) -> String {
    let line = serde_json::json!({ "timestamp": at, "type": kind, "payload": payload });
    format!("{line}\n")
}

fn count(at: &str, total: (u64, u64, u64), last: (u64, u64, u64)) -> String {
    let counts = |(input, cached, output): (u64, u64, u64)| {
        serde_json::json!({ "input_tokens": input, "cached_input_tokens": cached, "output_tokens": output,
            "reasoning_output_tokens": 0, "total_tokens": input + output })
    };
    codex(
        "event_msg",
        at,
        serde_json::json!({ "type": "token_count", "info": {
            "total_token_usage": counts(total), "last_token_usage": counts(last), "model_context_window": 1000 } }),
    )
}

fn tokens(input: u64, cache_read: u64, cache_write: u64, output: u64) -> Tokens {
    Tokens {
        input,
        cache_read,
        cache_write,
        output,
    }
}

#[test]
fn a_claude_reply_written_in_several_lines_counts_once_with_its_last_counts() {
    let f = Fixture::new();
    let at = hours_ago(1);
    f.write(
        "claude/project/chat.jsonl",
        &[
            claude("a", "claude-opus", &at, 1),
            claude("a", "claude-opus", &at, 40),
            claude("b", "claude-opus", &at, 7),
        ],
    );
    let history = f.read(7);
    assert_eq!(history.rows.len(), 1);
    assert_eq!(history.rows[0].tokens, tokens(20, 200, 10, 47));
    assert_eq!(history.rows[0].model, "claude-opus");
}

#[test]
fn a_reply_copied_into_a_resumed_chat_counts_once() {
    let f = Fixture::new();
    let line = claude("a", "claude-opus", &hours_ago(1), 40);
    f.write("claude/p/one.jsonl", std::slice::from_ref(&line));
    f.write(
        "claude/p/two.jsonl",
        &[line, claude("b", "claude-opus", &hours_ago(1), 2)],
    );
    assert_eq!(f.read(7).rows[0].tokens.output, 42);
}

#[test]
fn claude_code_replies_with_no_request_and_lines_it_cannot_read_are_left_out() {
    let f = Fixture::new();
    f.write(
        "claude/p/one.jsonl",
        &[
            claude("a", "<synthetic>", &hours_ago(1), 40),
            "{\"type\":\"assistant\",\"usage\" broken\n".to_string(),
            "{\"type\":\"user\",\"message\":{\"content\":\"the \\\"usage\\\" of \\\"assistant\\\"\"}}\n"
                .to_string(),
        ],
    );
    let history = f.read(7);
    assert!(history.rows.is_empty());
    assert_eq!(history.unread_files, 0);
}

#[test]
fn codex_counts_what_each_total_adds_under_the_model_of_its_turn() {
    let f = Fixture::new();
    let at = hours_ago(1);
    f.write(
        "codex/2026/12/31/rollout.jsonl",
        &[
            codex("session_meta", &at, serde_json::json!({ "id": "t" })),
            codex("turn_context", &at, serde_json::json!({ "model": "gpt-a" })),
            count(&at, (100, 60, 10), (100, 60, 10)),
            // Codex writes the same total again when only the limits changed.
            count(&at, (100, 60, 10), (100, 60, 10)),
            codex("turn_context", &at, serde_json::json!({ "model": "gpt-b" })),
            count(&at, (300, 160, 30), (200, 100, 20)),
        ],
    );
    let rows = f.read(7).rows;
    let read: Vec<(&str, Tokens)> = rows.iter().map(|r| (r.model.as_str(), r.tokens)).collect();
    assert_eq!(
        read,
        vec![
            ("gpt-a", tokens(40, 60, 0, 10)),
            ("gpt-b", tokens(100, 100, 0, 20)),
        ]
    );
}

#[test]
fn a_codex_total_that_starts_again_counts_the_request_itself() {
    let f = Fixture::new();
    let at = hours_ago(1);
    f.write(
        "codex/rollout.jsonl",
        &[
            // A thread that continues another starts with its total.
            count(&at, (9_000, 0, 900), (100, 0, 10)),
            count(&at, (50, 0, 5), (50, 0, 5)),
        ],
    );
    assert_eq!(f.read(7).rows[0].tokens, tokens(150, 0, 0, 15));
}

fn meta(id: &str, parent: Option<&str>, at: &str) -> String {
    codex(
        "session_meta",
        at,
        serde_json::json!({ "id": id, "forked_from_id": parent }),
    )
}

fn by_day(history: &TokenUsageHistory) -> Vec<(i64, u64)> {
    let today = now().date_naive();
    let row = |r: &TokenUsageRow| ((today - r.day).num_days(), r.tokens.output);
    history.rows.iter().map(row).collect()
}

#[test]
fn a_fork_leaves_what_it_copied_to_the_thread_and_the_day_that_made_it() {
    let f = Fixture::new();
    let (then, today) = (hours_ago(72), hours_ago(1));
    let first = |at: &str| count(at, (100, 0, 10), (100, 0, 10));
    // Read before its parent, and copied with today's times.
    f.write(
        "codex/a-fork.jsonl",
        &[
            meta("f", Some("p"), &today),
            meta("p", None, &today),
            first(&today),
            count(&today, (300, 0, 30), (200, 0, 20)),
        ],
    );
    f.write("codex/z-parent.jsonl", &[meta("p", None, &then), first(&then)]);
    // A fork of the fork copies both.
    f.write(
        "codex/b-fork.jsonl",
        &[
            meta("g", Some("f"), &today),
            first(&today),
            count(&today, (300, 0, 30), (200, 0, 20)),
            count(&today, (301, 0, 31), (1, 0, 1)),
        ],
    );
    assert_eq!(by_day(&f.read(7)), vec![(3, 10), (0, 21)]);
}

#[test]
fn equal_counts_of_threads_that_are_not_related_all_count() {
    let f = Fixture::new();
    let at = hours_ago(1);
    let first = || count(&at, (100, 0, 10), (100, 0, 10));
    let second = || count(&at, (200, 0, 20), (100, 0, 10));
    f.write("codex/a.jsonl", &[meta("a", None, &at), first(), second()]);
    f.write("codex/b.jsonl", &[meta("b", None, &at), first()]);
    f.write(
        "codex/c.jsonl",
        &[meta("c", Some("b"), &at), first(), second()],
    );
    assert_eq!(f.read(7).rows[0].tokens, tokens(400, 0, 0, 40));
}

#[test]
fn a_fork_whose_parent_is_gone_counts_only_what_came_after_its_copy() {
    let f = Fixture::new();
    f.write(
        "codex/fork.jsonl",
        &[
            meta("f", Some("gone"), &hours_ago(2)),
            count(&hours_ago(2), (900, 0, 90), (900, 0, 90)),
            count(&hours_ago(1), (1000, 0, 100), (100, 0, 10)),
        ],
    );
    assert_eq!(f.read(7).rows[0].tokens, tokens(100, 0, 0, 10));
}

#[test]
fn growth_is_read_even_when_the_file_time_stays() {
    let f = Fixture::new();
    let at = hours_ago(1);
    let path = f.write("claude/p/one.jsonl", &[claude("a", "m", &at, 40)]);
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(f.read(7).rows[0].tokens.output, 40);
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(claude("b", "m", &at, 2).as_bytes()).unwrap();
    file.set_modified(time).unwrap();
    assert_eq!(f.read(7).rows[0].tokens.output, 42);
}

/// A name longer than a file system allows fails to open as no missing folder does.
#[test]
fn a_folder_that_cannot_be_read_is_told_and_keeps_its_counts() {
    let f = Fixture::new();
    f.write("claude/p/one.jsonl", &[claude("a", "m", &hours_ago(1), 40)]);
    f.read(7);
    let roots = [TranscriptRoot {
        agent: TranscriptAgent::Claude,
        dir: f.root.path().join("x".repeat(4096)),
    }];
    let offset = FixedOffset::east_opt(0).unwrap();
    let history = f.reader.read(&roots, 7, offset, now());
    assert_eq!(history.unread_files, 1);
    assert_eq!(history.rows[0].tokens.output, 40);
}

#[test]
fn a_transcript_is_read_on_from_its_last_whole_line() {
    let f = Fixture::new();
    let at = hours_ago(1);
    let path = f.write("claude/p/one.jsonl", &[claude("a", "claude-opus", &at, 40)]);
    let next = claude("b", "claude-opus", &at, 2);
    let (head, tail) = next.split_at(30);
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(head.as_bytes()).unwrap();
    assert_eq!(f.read(7).rows[0].tokens.output, 40);

    file.write_all(tail.as_bytes()).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    assert_eq!(f.read(7).rows[0].tokens.output, 42);

    // A shorter file under the same name is another transcript.
    fs::write(&path, claude("c", "claude-opus", &at, 3)).unwrap();
    assert_eq!(f.read(7).rows[0].tokens.output, 3);
}

#[test]
fn days_follow_the_time_zone_of_the_client_and_the_asked_range() {
    let f = Fixture::new();
    f.write(
        "claude/p/one.jsonl",
        &[
            claude("a", "m", &hours_ago(10), 1), // 02:00 UTC today
            claude("b", "m", &hours_ago(24 * 6), 2),
            claude("c", "m", &hours_ago(24 * 7), 4),
        ],
    );
    let today = now().date_naive();
    let week = f.read(7);
    assert_eq!((today - week.since).num_days(), 6);
    assert_eq!(by_day(&week), vec![(6, 2), (0, 1)]);
    // Five hours west, 02:00 UTC is still yesterday.
    assert_eq!(by_day(&f.read_in(7, -300)), vec![(6, 2), (1, 1)]);
    assert_eq!(by_day(&f.read(1)), vec![(0, 1)]);
}

#[cfg(unix)]
#[test]
fn a_folder_linked_from_an_account_is_read_once() {
    let f = Fixture::new();
    f.write("claude/p/one.jsonl", &[claude("a", "m", &hours_ago(1), 40)]);
    let link = f.root.path().join("account");
    std::os::unix::fs::symlink(f.root.path().join("claude"), &link).unwrap();
    let mut roots = f.roots();
    roots.push(TranscriptRoot {
        agent: TranscriptAgent::Claude,
        dir: link,
    });
    let (found, unread) = transcripts(&roots, SystemTime::UNIX_EPOCH);
    assert_eq!(unread, 0);
    assert_eq!(found.len(), 1);
}

#[test]
fn the_answer_holds_no_text_of_the_chat_and_no_path() {
    let f = Fixture::new();
    f.write(
        "claude/private-project/one.jsonl",
        &[claude("a", "m", &hours_ago(1), 40)],
    );
    let answer = serde_json::to_string(&f.read(7)).unwrap();
    assert!(!answer.contains("secret") && !answer.contains("private-project"));
}
