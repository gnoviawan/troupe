use std::fs;
use std::io::Write as _;

use chrono::TimeDelta;
use serde_json::{json, Value};

use super::super::{TokenUsageReader, TokenUsageRow, TranscriptAgent, TranscriptRoot};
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

    fn write(&self, name: &str, lines: &[String]) -> PathBuf {
        let dir = self.root.path().join("--work-project--");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.jsonl"));
        fs::write(&path, lines.concat()).unwrap();
        path
    }

    fn read(&self) -> Vec<TokenUsageRow> {
        let roots = [TranscriptRoot {
            agent: TranscriptAgent::Pi,
            dir: self.root.path().to_path_buf(),
        }];
        let offset = chrono::FixedOffset::east_opt(0).unwrap();
        self.reader.read(&roots, 7, offset, now()).rows
    }

    /// Model and output tokens of each row.
    fn outputs(&self) -> Vec<(String, u64)> {
        self.read()
            .into_iter()
            .map(|row| (row.model, row.tokens.output))
            .collect()
    }
}

fn now() -> DateTime<Utc> {
    let day = Utc::now().date_naive().and_hms_opt(12, 0, 0).unwrap();
    day.and_utc()
}

fn at(minutes: i64) -> String {
    (now() - TimeDelta::minutes(minutes)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn line(value: Value) -> String {
    format!("{value}\n")
}

fn usage(output: u64) -> Value {
    json!({ "input": 10, "output": output, "cacheRead": 100, "cacheWrite": 5,
        "cacheWrite1h": 5, "reasoning": 1, "totalTokens": 115 + output,
        "cost": { "input": 0.1, "output": 0.2, "cacheRead": 0, "cacheWrite": 0, "total": 0.3 } })
}

fn header(id: &str) -> String {
    line(json!({ "type": "session", "version": 3, "id": id, "timestamp": at(60), "cwd": "/work" }))
}

fn entry(kind: &str, id: &str, mut fields: Value) -> String {
    fields["type"] = json!(kind);
    fields["id"] = json!(id);
    fields["parentId"] = Value::Null;
    fields["timestamp"] = json!(at(30));
    line(fields)
}

fn message(id: &str, message: Value) -> String {
    entry("message", id, json!({ "message": message }))
}

fn reply(id: &str, model: &str, output: u64) -> String {
    message(
        id,
        json!({ "role": "assistant", "content": [{ "type": "text", "text": "secret" }],
            "api": "anthropic-messages", "provider": "anthropic", "model": model,
            "usage": usage(output), "stopReason": "stop", "timestamp": 1_733_234_402_000_u64 }),
    )
}

fn summary(kind: &str, id: &str, output: u64) -> String {
    entry(
        kind,
        id,
        json!({ "summary": "secret", "firstKeptEntryId": "a", "tokensBefore": 900,
            "details": { "usage": "anything" }, "usage": usage(output) }),
    )
}

fn model_change(id: &str, model: &str) -> String {
    entry(
        "model_change",
        id,
        json!({ "provider": "openai", "modelId": model }),
    )
}

fn row(model: &str, output: u64) -> (String, u64) {
    (model.to_string(), output)
}

#[test]
fn a_pi_reply_counts_under_its_model_and_the_agent_pi() {
    let f = Fixture::new();
    f.write("one", &[header("s1"), reply("a1b2c3d4", "claude-x", 40)]);
    let rows = f.read();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].agent, TranscriptAgent::Pi);
    assert_eq!(rows[0].model, "claude-x");
    assert_eq!(
        rows[0].tokens,
        Tokens {
            input: 10,
            cache_read: 100,
            cache_write: 5,
            output: 40,
        }
    );
    let wire = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(wire["agent"], "pi");
    assert!(!wire.to_string().contains("secret"));
}

#[test]
fn the_model_that_answered_is_the_one_counted() {
    let f = Fixture::new();
    f.write(
        "one",
        &[message(
            "a",
            json!({ "role": "assistant", "model": "auto", "responseModel": "real",
                "usage": usage(3) }),
        )],
    );
    assert_eq!(f.outputs(), vec![row("real", 3)]);
}

#[test]
fn usage_entries_summaries_and_tool_usage_count() {
    let f = Fixture::new();
    f.write(
        "one",
        &[
            header("s1"),
            summary("compaction", "early", 1),
            model_change("m", "gpt-a"),
            summary("compaction", "c1", 2),
            reply("r", "gpt-b", 4),
            summary("branch_summary", "b1", 8),
            entry(
                "usage",
                "u",
                json!({ "kind": "some_new_kind", "provider": "openai", "model": "gpt-c",
                    "usage": usage(16), "note": "explorer" }),
            ),
            message(
                "t",
                json!({ "role": "toolResult", "toolName": "codemode", "content": [],
                    "details": { "usage": { "input": 999 } }, "usage": usage(32) }),
            ),
        ],
    );
    assert_eq!(
        f.outputs(),
        vec![
            row("gpt-a", 2),
            row("gpt-b", 12),
            row("gpt-c", 16),
            row("unknown", 33),
        ]
    );
}

#[test]
fn entries_without_usage_of_their_own_are_left_out() {
    let f = Fixture::new();
    let zero = json!({ "input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0 });
    f.write(
        "one",
        &[
            header("s1"),
            message("u", json!({ "role": "user", "content": "\"usage\"" })),
            message(
                "t",
                json!({ "role": "toolResult", "details": { "usage": usage(50) } }),
            ),
            message("c", json!({ "role": "custom", "usage": usage(50) })),
            entry("custom", "x", json!({ "data": { "usage": usage(50) } })),
            entry("custom", "y", json!({ "usage": usage(50), "model": 7 })),
            entry(
                "compaction",
                "k",
                json!({ "summary": "s", "details": { "usage": 1 } }),
            ),
            message(
                "e",
                json!({ "role": "assistant", "model": "m", "usage": zero, "stopReason": "error" }),
            ),
            "{\"type\":\"usage\" broken\n".to_string(),
        ],
    );
    assert!(f.read().is_empty());
}

#[test]
fn odd_counts_an_extension_wrote_do_not_lose_the_entry() {
    let f = Fixture::new();
    f.write(
        "one",
        &[entry(
            "usage",
            "u",
            json!({ "kind": "k", "usage": { "input": -4, "output": 6.6, "cacheRead": null } }),
        )],
    );
    let rows = f.read();
    assert_eq!(rows[0].model, "unknown");
    assert_eq!(
        rows[0].tokens,
        Tokens {
            output: 7,
            ..Tokens::default()
        }
    );
}

#[test]
fn entries_a_fork_copied_count_once() {
    let f = Fixture::new();
    let copied = [reply("a", "m", 40), summary("compaction", "c", 2)];
    let mut parent = vec![header("parent")];
    parent.extend(copied.iter().cloned());
    let mut fork = vec![header("fork")];
    fork.extend(copied.iter().cloned());
    fork.push(reply("b", "m", 1));
    f.write("parent", &parent);
    f.write("fork", &fork);
    assert_eq!(f.outputs(), vec![row("m", 43)]);
}

#[test]
fn the_same_id_at_another_time_is_another_entry() {
    let f = Fixture::new();
    let first = reply("a", "m", 40);
    let other = first.replace(&at(30), &at(20));
    f.write("one", &[first]);
    f.write("two", &[other]);
    assert_eq!(f.outputs(), vec![row("m", 80)]);
}

#[test]
fn a_version_1_entry_without_an_id_counts() {
    let f = Fixture::new();
    let old = line(json!({ "type": "message", "timestamp": at(5),
        "message": { "role": "assistant", "model": "m", "usage": usage(9) } }));
    f.write("one", &[old]);
    assert_eq!(f.outputs(), vec![row("m", 9)]);
}

#[test]
fn a_summary_appended_later_keeps_the_model_read_before() {
    let f = Fixture::new();
    let path = f.write("one", &[reply("a", "m", 40)]);
    assert_eq!(f.outputs(), vec![row("m", 40)]);
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(summary("compaction", "c", 2).as_bytes())
        .unwrap();
    assert_eq!(f.outputs(), vec![row("m", 42)]);
}

fn settings(agent_dir: &Path, text: &str) {
    fs::create_dir_all(agent_dir).unwrap();
    fs::write(agent_dir.join("settings.json"), text).unwrap();
}

#[test]
fn sessions_are_in_the_config_folder_by_default() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path();
    let home = Some(base);
    let default = base.join(".pi").join("agent").join("sessions");
    assert_eq!(sessions_dir_from(home, None, None), Some(default.clone()));
    assert_eq!(sessions_dir_from(home, Some(""), Some("")), Some(default));
    assert_eq!(
        sessions_dir_from(home, Some("~/pi-work"), None),
        Some(base.join("pi-work").join("sessions"))
    );
    assert_eq!(
        sessions_dir_from(home, Some("~"), None),
        Some(base.join("sessions"))
    );
    assert_eq!(sessions_dir_from(None, None, None), None);
}

#[test]
fn the_session_variable_wins_over_the_setting() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path();
    let home = Some(base);
    settings(
        &base.join("pi-work"),
        "\u{feff}{\"sessionDir\": \"~/from-setting\"}",
    );
    assert_eq!(
        sessions_dir_from(home, Some("~/pi-work"), None),
        Some(base.join("from-setting"))
    );
    let chosen = base.join("from-env");
    assert_eq!(
        sessions_dir_from(home, Some("~/pi-work"), chosen.to_str()),
        Some(chosen.clone())
    );
    assert_eq!(sessions_dir_from(None, None, chosen.to_str()), Some(chosen));
}

#[test]
fn a_setting_that_names_no_usable_folder_leaves_the_default() {
    let home = tempfile::tempdir().unwrap();
    let agent_dir = home.path().join(".pi").join("agent");
    for text in [
        "",
        "{ broken",
        "[]",
        "{}",
        "{\"sessionDir\": \"\"}",
        "{\"sessionDir\": 3}",
        "{\"sessionDir\": \".pi/sessions\"}",
    ] {
        settings(&agent_dir, text);
        assert_eq!(
            sessions_dir_from(Some(home.path()), None, None),
            Some(agent_dir.join("sessions")),
            "{text}"
        );
    }
}
