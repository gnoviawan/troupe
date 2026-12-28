//! #2251: the bounded tail payload equals the pre-#2251 one for every
//! `limit`, and parses only what the tail needs.

use super::tail_scan::FULL_PARSES;
use super::*;
use serde_json::json;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-tail-scan-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

async fn open_store(root: &Path, session_id: &str) -> Arc<SessionPersistence> {
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: session_id.to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    persistence
}

/// Deterministic xorshift, so a failing log is reproducible.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// Builds a session log through the real writer (so records land in
/// `messages.jsonl` or `tool-calls.jsonl` as in production).
struct LogBuilder<'a> {
    persistence: &'a SessionPersistence,
    session_id: &'a str,
    seq: u64,
    rng: Rng,
    tool_ids: Vec<String>,
    plans: bool,
}

impl<'a> LogBuilder<'a> {
    fn new(persistence: &'a SessionPersistence, session_id: &'a str, seed: u64) -> Self {
        Self {
            persistence,
            session_id,
            seq: 0,
            rng: Rng(seed),
            tool_ids: Vec::new(),
            plans: false,
        }
    }

    /// Adds a plan after each usage report, to prove that the payloads agree
    /// on both. A log that measures how much is parsed goes without: the extra
    /// lines leave fewer messages in the same window.
    fn with_plans(mut self) -> Self {
        self.plans = true;
        self
    }

    fn push(&mut self, type_: &str, mut payload: Value) {
        self.seq += 1;
        if let Some(object) = payload.as_object_mut() {
            object.insert("sessionId".into(), json!(self.session_id));
        }
        self.persistence
            .enqueue_event(PersistedEventRecord {
                schema_version: SESSION_SCHEMA_VERSION,
                session_id: self.session_id.to_string(),
                seq: self.seq,
                type_: type_.to_string(),
                recorded_at: 1_000 + self.seq,
                payload,
            })
            .unwrap();
    }

    fn chunks(&mut self, role: &str, count: usize) {
        for index in 0..count {
            let content = match self.rng.below(20) {
                0 => Value::Null,
                1 => json!({"type": "text", "text": ""}),
                2 => json!({"type": "image", "data": "aGk=", "mimeType": "image/png"}),
                _ => json!({"type": "text", "text": format!("{role} {} {index} ", self.seq)}),
            };
            self.push("message_chunk", json!({"role": role, "content": content}));
        }
    }

    fn tool_call(&mut self, parent: Option<&str>) -> String {
        let id = format!("tool-{}", self.seq + 1);
        let kind = ["edit", "read", "execute", "delete", "move", "think"][self.rng.below(6) as usize];
        let mut tool = json!({
            "toolCallId": id,
            "kind": kind,
            "status": "pending",
            "title": format!("Tool {}", self.seq),
            "content": [{"type": "content", "content": {"type": "text", "text": "x".repeat(200)}}],
            "rawInput": {"command": "y".repeat(300)},
        });
        if self.rng.chance(60) {
            tool["locations"] = json!([{"path": format!("src/file{}.rs", self.rng.below(9))}]);
        }
        if let Some(parent) = parent {
            tool["_meta"] = json!({"claudeCode": {"parentToolUseId": parent, "toolName": "Edit"}});
        }
        self.push("tool_call", json!({"toolCall": tool}));
        self.tool_ids.push(id.clone());
        id
    }

    /// Updates for `id`, or for an earlier (or unknown) call.
    fn updates(&mut self, id: &str, count: usize) {
        for index in 0..count {
            let target = match self.rng.below(10) {
                0 => "tool-unknown".to_string(),
                1 if !self.tool_ids.is_empty() => {
                    let pick = self.rng.below(self.tool_ids.len() as u64) as usize;
                    self.tool_ids[pick].clone()
                }
                _ => id.to_string(),
            };
            let mut update = json!({"toolCallId": target});
            match self.rng.below(6) {
                0 => update["status"] = json!("in_progress"),
                1 => update["diffStat"] = json!({"added": index, "removed": 1}),
                2 => update["locations"] = json!([{"path": format!("src/moved{index}.rs")}]),
                3 => update["kind"] = json!("edit"),
                4 => {
                    update["content"] =
                        json!([{"type": "content", "content": {"type": "text", "text": "z".repeat(500)}}])
                }
                _ => update["status"] = json!("completed"),
            }
            self.push("tool_call_update", json!({"update": update}));
        }
    }

    fn subagent(&mut self) {
        let dispatch = format!("dispatch-{}", self.seq + 1);
        self.push(
            "tool_call",
            json!({"toolCall": {
                "toolCallId": dispatch,
                "kind": "think",
                "status": "in_progress",
                "title": "Task",
                "content": [{"type": "content", "content": {"type": "text", "text": "brief"}}],
                "_meta": {"termul/subagent": {"agent": "worker", "state": "running"}},
            }}),
        );
        for index in 0..self.rng.below(12) {
            if self.rng.chance(30) {
                let child = self.tool_call(Some(&dispatch));
                self.updates(&child, 2);
            } else {
                self.push(
                    "message_chunk",
                    json!({
                        "role": "agent",
                        "parentToolCallId": dispatch,
                        "messageId": format!("m{}", index / 3),
                        "content": {"type": "text", "text": format!("sub {index} ")},
                    }),
                );
            }
        }
        self.push(
            "tool_call_update",
            json!({"update": {
                "toolCallId": dispatch,
                "status": "completed",
                "content": [{"type": "content", "content": {"type": "text", "text": "result"}}],
                "_meta": {"termul/subagent": {"agent": "worker", "state": "done"}},
            }}),
        );
    }

    /// One turn; `run` bounds each chunk run's length.
    fn turn(&mut self, turn: usize, run: u64, complete: bool) {
        let turn_id = format!("turn-{turn}");
        if self.rng.chance(4) {
            self.push(
                "agent_switch",
                json!({"fromConfigId": "one", "toConfigId": "two", "newSessionId": "s2", "summaryText": "s"}),
            );
        }
        if self.rng.chance(10) {
            self.push(
                "commands_update",
                json!({"availableCommands": [{"name": format!("cmd{turn}"), "description": "d"}]}),
            );
        }
        if self.rng.chance(8) {
            self.push(
                "config_options_update",
                json!({"configOptions": [{"id": "model", "currentValue": format!("m{turn}"), "options": []}]}),
            );
        }
        let prompt_turn = if self.rng.chance(5) { Value::Null } else { json!(turn_id) };
        self.push(
            "user_prompt",
            json!({"turnId": prompt_turn, "content": [{"type": "text", "text": format!("prompt {turn}")}]}),
        );
        for _ in 0..1 + self.rng.below(4) {
            let role = if self.rng.chance(30) { "thought" } else { "agent" };
            let count = 1 + self.rng.below(run) as usize;
            self.chunks(role, count);
            if self.rng.chance(10) {
                self.push("usage_update", json!({"used": self.seq, "size": 1000}));
                if self.plans {
                    self.push(
                        "plan_update",
                        json!({"plan": {"entries": [{"content": format!("step {turn}")}]}}),
                    );
                }
            }
            match self.rng.below(5) {
                0 => self.subagent(),
                1 | 2 => {
                    let id = self.tool_call(None);
                    let count = self.rng.below(8) as usize;
                    self.updates(&id, count);
                }
                _ => {}
            }
        }
        if complete {
            let stop = match self.rng.below(8) {
                0 => json!({"turnId": turn_id, "stopReason": "error", "error": {"message": "boom", "code": -32603}}),
                1 => json!({"turnId": turn_id, "stopReason": "interrupted"}),
                _ => json!({"turnId": turn_id, "stopReason": "end_turn"}),
            };
            self.push("prompt_complete", stop);
        }
    }
}

/// Compare the bounded tail with the pre-#2251 one, byte for byte. Both
/// must succeed: the fixture is a healthy log.
async fn assert_matches_legacy(
    persistence: &Arc<SessionPersistence>,
    session_id: &str,
    limits: impl IntoIterator<Item = usize>,
) {
    assert_matches_legacy_or_fails_alike(persistence, session_id, limits, true).await;
}

/// [`assert_matches_legacy`], also accepting the same error from both when
/// `healthy` is false (a damaged log).
async fn assert_matches_legacy_or_fails_alike(
    persistence: &Arc<SessionPersistence>,
    session_id: &str,
    limits: impl IntoIterator<Item = usize>,
    healthy: bool,
) {
    for limit in limits {
        let bounded = persistence.session_payload_tail_whole_async(session_id, limit).await;
        let legacy = persistence
            .session_payload_tail_legacy_async(session_id, limit)
            .await;
        match (bounded, legacy) {
            (Ok(bounded), Ok(legacy)) => assert_eq!(
                serde_json::to_string(&bounded).unwrap(),
                serde_json::to_string(&legacy).unwrap(),
                "payload differs at limit {limit}"
            ),
            (Err(bounded), Err(legacy)) if !healthy => {
                assert_eq!(bounded.to_string(), legacy.to_string(), "limit {limit}")
            }
            (bounded, legacy) => panic!(
                "limit {limit}: bounded ok={} legacy ok={}",
                bounded.is_ok(),
                legacy.is_ok()
            ),
        }
    }
}

fn limits(total: usize) -> Vec<usize> {
    let mut limits: Vec<usize> = (0..=24).collect();
    limits.extend([30, 37, 50, 64, 100, 150, 200, total, total + 1, total + 7]);
    limits
}

#[tokio::test]
async fn bounded_tail_matches_legacy_for_many_limits() {
    for seed in [7u64, 99, 2025] {
        let root = temp_dir("many-limits");
        let session_id = format!("tail-many-{seed}");
        let persistence = open_store(&root, &session_id).await;
        let mut log = LogBuilder::new(&persistence, &session_id, seed).with_plans();
        for turn in 0..60 {
            log.turn(turn, 6, turn < 59 || seed != 7);
        }
        persistence.flush_session(&session_id).await.unwrap();
        let total = persistence.metadata(&session_id).unwrap().message_count as usize;
        assert_matches_legacy(&persistence, &session_id, limits(total)).await;
        let _ = fs::remove_dir_all(root);
    }
}

/// Long chunk runs: the 4x line window folds fewer than `limit` bubbles,
/// which used to fall back to a full replay.
#[tokio::test]
async fn bounded_tail_matches_legacy_on_a_chunk_heavy_chat() {
    let root = temp_dir("chunk-heavy");
    let session_id = "tail-chunk-heavy";
    let persistence = open_store(&root, session_id).await;
    let mut log = LogBuilder::new(&persistence, session_id, 11).with_plans();
    for turn in 0..40 {
        log.turn(turn, 80, true);
    }
    persistence.flush_session(session_id).await.unwrap();
    let total = persistence.metadata(session_id).unwrap().message_count as usize;
    assert_matches_legacy(&persistence, session_id, limits(total)).await;
    let _ = fs::remove_dir_all(root);
}

/// One run longer than the deepen ceiling: the old path replayed everything.
#[tokio::test]
async fn bounded_tail_matches_legacy_past_the_deepen_ceiling() {
    let root = temp_dir("ceiling");
    let session_id = "tail-ceiling";
    let persistence = open_store(&root, session_id).await;
    let mut log = LogBuilder::new(&persistence, session_id, 5).with_plans();
    // An early switch: at limit 0 the full payload keeps every marker, also
    // ones older than the turn the fold starts at.
    log.push(
        "agent_switch",
        json!({"fromConfigId": "one", "toConfigId": "two", "newSessionId": "s2", "summaryText": "s"}),
    );
    for turn in 0..6 {
        log.turn(turn, 5, true);
    }
    log.push(
        "user_prompt",
        json!({"turnId": "long", "content": [{"type": "text", "text": "go"}]}),
    );
    for index in 0..(TAIL_DEEPEN_MAX_LINES + 300) {
        log.push(
            "message_chunk",
            json!({"role": "agent", "content": {"type": "text", "text": format!("{index} ")}}),
        );
    }
    persistence.flush_session(session_id).await.unwrap();
    let total = persistence.metadata(session_id).unwrap().message_count as usize;
    assert_matches_legacy(&persistence, session_id, [0, 1, 2, 3, 5, 10, total, total + 2]).await;
    let _ = fs::remove_dir_all(root);
}

/// The read is bounded: a long log's tail parses O(limit) records in full,
/// where the old path parsed the whole tool log (and, on its fallback, the
/// whole transcript).
#[tokio::test]
async fn bounded_tail_parses_o_limit_records_of_a_large_log() {
    let root = temp_dir("large");
    let session_id = "tail-large-log";
    let persistence = open_store(&root, session_id).await;
    let mut log = LogBuilder::new(&persistence, session_id, 42);
    for turn in 0..1_200 {
        log.turn(turn, 6, true);
    }
    persistence.flush_session(session_id).await.unwrap();
    let dir = persistence
        .session_dir(&persistence.metadata(session_id).unwrap().storage_key)
        .unwrap();
    let tool_records = fs::read(dir.join(TOOL_CALLS_FILE))
        .unwrap()
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .count();
    assert!(tool_records > 10_000, "tool log too small: {tool_records}");

    for limit in [1usize, 10, 50] {
        FULL_PARSES.lock().remove(session_id);
        let payload = persistence
            .session_payload_tail_async(session_id, limit)
            .await
            .unwrap();
        assert_eq!(payload.messages.len(), limit);
        let parsed = FULL_PARSES.lock().get(session_id).copied().unwrap_or(0);
        // The window (4x limit lines, deepened at most a few times) plus
        // the re-read of each subagent dispatch's content.
        let dispatches = payload
            .tool_calls
            .iter()
            .filter(|call| call.content.is_some())
            .count();
        assert!(
            parsed <= 16 * limit + 64 + dispatches,
            "limit {limit}: parsed {parsed} records in full of {tool_records} tool records"
        );
    }
    assert_matches_legacy(&persistence, session_id, [1, 10, 50]).await;
    let _ = fs::remove_dir_all(root);
}

/// Same, when the tail must reproduce the full payload (long runs).
#[tokio::test]
async fn bounded_full_equivalent_tail_parses_only_the_kept_turns() {
    let root = temp_dir("large-chunky");
    let session_id = "tail-large-chunky";
    let persistence = open_store(&root, session_id).await;
    let mut log = LogBuilder::new(&persistence, session_id, 8);
    for turn in 0..400 {
        log.turn(turn, 60, true);
    }
    persistence.flush_session(session_id).await.unwrap();
    let metadata = persistence.metadata(session_id).unwrap();
    let all_records = metadata.last_seq as usize;

    let limit = 10;
    FULL_PARSES.lock().remove(session_id);
    let payload = persistence
        .session_payload_tail_async(session_id, limit)
        .await
        .unwrap();
    assert_eq!(payload.messages.len(), limit);
    let parsed = FULL_PARSES.lock().get(session_id).copied().unwrap_or(0);
    assert!(
        parsed * 10 < all_records,
        "parsed {parsed} of {all_records} records in full"
    );
    assert_matches_legacy(&persistence, session_id, [limit]).await;
    let _ = fs::remove_dir_all(root);
}

/// Damage written while the store is open (a restart would repair a torn
/// tail first) fails or succeeds exactly as before.
#[tokio::test]
async fn bounded_tail_edge_cases_match_legacy() {
    type Damage = fn(&Path);
    let cases: [(&str, Damage); 6] = [
        ("torn-tool-tail", |dir| {
            append(&dir.join(TOOL_CALLS_FILE), b"{\"schemaVersion\":1,\"sess");
        }),
        ("torn-message-tail", |dir| {
            append(&dir.join(MESSAGES_FILE), b"{\"schemaVersion\":1,\"sess");
        }),
        ("corrupt-tool-line", |dir| {
            corrupt_line(&dir.join(TOOL_CALLS_FILE), 3);
        }),
        ("corrupt-early-message-line", |dir| {
            corrupt_line(&dir.join(MESSAGES_FILE), 2);
        }),
        ("unordered-tool-log", |dir| {
            let path = dir.join(TOOL_CALLS_FILE);
            let text = fs::read_to_string(&path).unwrap();
            let mut lines: Vec<&str> = text.lines().collect();
            lines.swap(1, 2);
            fs::write(&path, lines.join("\n") + "\n").unwrap();
        }),
        ("blank-lines", |dir| {
            append(&dir.join(TOOL_CALLS_FILE), b"\n\n");
            append(&dir.join(MESSAGES_FILE), b"\n");
        }),
    ];
    for (label, damage) in cases {
        let root = temp_dir(label);
        let session_id = format!("tail-edge-{label}");
        let persistence = open_store(&root, &session_id).await;
        let mut log = LogBuilder::new(&persistence, &session_id, 3);
        for turn in 0..30 {
            log.turn(turn, 30, true);
        }
        persistence.flush_session(&session_id).await.unwrap();
        let dir = persistence
            .session_dir(&persistence.metadata(&session_id).unwrap().storage_key)
            .unwrap();
        damage(&dir);
        assert_matches_legacy_or_fails_alike(&persistence, &session_id, [1, 3, 8, 20, 400], false)
            .await;
        let _ = fs::remove_dir_all(root);
    }
}

/// A pre-#1688 log: subagent text (one chunk with its key spelled with a
/// `\u` escape) and a `tool_call` written to `messages.jsonl`. The
/// full-equivalent tail must fold them like the full replay does.
#[tokio::test]
async fn bounded_tail_matches_legacy_with_tool_records_in_the_messages_log() {
    let root = temp_dir("legacy-messages");
    let session_id = "tail-legacy-messages";
    let persistence = open_store(&root, session_id).await;
    let mut log = LogBuilder::new(&persistence, session_id, 17);
    for turn in 0..10 {
        log.turn(turn, 80, true);
    }
    log.push(
        "user_prompt",
        json!({"turnId": "legacy", "content": [{"type": "text", "text": "dispatch"}]}),
    );
    log.push(
        "tool_call",
        json!({"toolCall": {
            "toolCallId": "dispatch-legacy",
            "kind": "think",
            "status": "in_progress",
            "title": "Task",
            "content": [{"type": "content", "content": {"type": "text", "text": "brief"}}],
            "_meta": {"termul/subagent": {"agent": "worker", "state": "running"}},
        }}),
    );
    // Seqs written by hand into `messages.jsonl` below.
    let mut hand: Vec<(u64, String)> = Vec::new();
    let hand_record = |seq: u64, type_: &str, payload: Value| {
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            seq,
            type_: type_.to_string(),
            recorded_at: 1_000 + seq,
            payload,
        };
        (seq, serde_json::to_string(&record).unwrap())
    };
    for (text, escaped) in [("legacy-plain ", false), ("legacy-escaped ", true)] {
        log.seq += 1;
        let (seq, mut line) = hand_record(
            log.seq,
            "message_chunk",
            json!({
                "role": "agent",
                "parentToolCallId": "dispatch-legacy",
                "messageId": "m-legacy",
                "content": {"type": "text", "text": text},
            }),
        );
        if escaped {
            line = line.replace("\"parentToolCallId\"", "\"\\u0070arentToolCallId\"");
            assert!(line.contains("\\u0070arent"));
        }
        hand.push((seq, line));
    }
    log.seq += 1;
    hand.push(hand_record(
        log.seq,
        "tool_call",
        json!({"toolCall": {"toolCallId": "legacy-tool", "kind": "read", "status": "completed", "title": "Read"}}),
    ));
    log.push(
        "tool_call_update",
        json!({"update": {
            "toolCallId": "dispatch-legacy",
            "status": "completed",
            "_meta": {"termul/subagent": {"agent": "worker", "state": "done"}},
        }}),
    );
    for turn in 10..20 {
        log.turn(turn, 80, true);
    }
    persistence.flush_session(session_id).await.unwrap();
    let dir = persistence
        .session_dir(&persistence.metadata(session_id).unwrap().storage_key)
        .unwrap();
    let path = dir.join(MESSAGES_FILE);
    let text = fs::read_to_string(&path).unwrap();
    let mut lines: Vec<(u64, String)> = text
        .lines()
        .map(|line| {
            let seq = serde_json::from_str::<Value>(line).unwrap()["seq"].as_u64().unwrap();
            (seq, line.to_string())
        })
        .chain(hand)
        .collect();
    lines.sort_by_key(|(seq, _)| *seq);
    let body: String = lines.into_iter().map(|(_, line)| line + "\n").collect();
    fs::write(&path, body).unwrap();

    let total = persistence.metadata(session_id).unwrap().message_count as usize;
    let limits = limits(total);
    assert_matches_legacy(&persistence, session_id, limits.clone()).await;
    // The subagent text reaches the dispatch's summary on the
    // full-equivalent path, the escaped key included.
    let mut folded = 0;
    for limit in limits {
        let payload = persistence
            .session_payload_tail_async(session_id, limit)
            .await
            .unwrap();
        let json = serde_json::to_string(&payload.tool_calls).unwrap();
        if json.contains("legacy-plain") {
            assert!(json.contains("legacy-escaped"), "limit {limit}: {json}");
            folded += 1;
        }
    }
    assert!(folded > 0, "no limit took the full-equivalent path");
    let _ = fs::remove_dir_all(root);
}

/// A chat with no tool records: an empty tool log reads like the full
/// replay, and a missing one fails (or not) exactly as before.
#[tokio::test]
async fn bounded_tail_matches_legacy_with_an_empty_or_missing_tool_log() {
    for missing in [false, true] {
        let root = temp_dir(if missing { "missing-tools" } else { "empty-tools" });
        let session_id = format!("tail-no-tools-{missing}");
        let persistence = open_store(&root, &session_id).await;
        let mut log = LogBuilder::new(&persistence, &session_id, 23);
        for turn in 0..12 {
            log.push(
                "user_prompt",
                json!({"turnId": format!("turn-{turn}"), "content": [{"type": "text", "text": "p"}]}),
            );
            log.chunks("agent", 1 + turn % 5);
            log.push(
                "prompt_complete",
                json!({"turnId": format!("turn-{turn}"), "stopReason": "end_turn"}),
            );
        }
        persistence.flush_session(&session_id).await.unwrap();
        let dir = persistence
            .session_dir(&persistence.metadata(&session_id).unwrap().storage_key)
            .unwrap();
        let tools = dir.join(TOOL_CALLS_FILE);
        if missing {
            let _ = fs::remove_file(&tools);
        } else {
            fs::write(&tools, b"").unwrap();
        }
        let total = persistence.metadata(&session_id).unwrap().message_count as usize;
        assert_matches_legacy_or_fails_alike(&persistence, &session_id, limits(total), missing)
            .await;
        let _ = fs::remove_dir_all(root);
    }
}

fn append(path: &Path, bytes: &[u8]) {
    use std::io::Write as _;
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

/// Replace line `index` with bytes no JSON parser accepts.
fn corrupt_line(path: &Path, index: usize) {
    let text = fs::read_to_string(path).unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[index] = "{not json".to_string();
    fs::write(path, lines.join("\n") + "\n").unwrap();
}

/// The light parse accepts and rejects the lines a full parse does.
#[test]
fn light_parse_agrees_with_the_full_parse() {
    let session = "s";
    let lines: [&[u8]; 9] = [
        br#"{"schemaVersion":1,"sessionId":"s","seq":1,"type":"tool_call","recordedAt":1,"payload":{"toolCall":{"toolCallId":"a","content":[1,{"x":[2]}]}}}"#,
        br#"{"schemaVersion":1,"sessionId":"s","seq":1,"type":"tool_call","recordedAt":1,"payload":"text"}"#,
        br#"{"schemaVersion":1,"sessionId":"s","seq":1,"type":"tool_call","recordedAt":1}"#,
        br#"{"schemaVersion":1,"sessionId":"s","seq":1,"type":"tool_call","recordedAt":1,"payload":{"toolCall":[1,2]}}"#,
        br#"{"schemaVersion":1,"sessionId":"s","seq":1,"seq":2,"type":"x","recordedAt":1,"payload":{}}"#,
        br#"{"schemaVersion":1,"sessionId":"t","seq":1,"type":"x","recordedAt":1,"payload":{}}"#,
        b"{\"schemaVersion\":1,\"sessionId\":\"s\",\"seq\":1,\"type\":\"x\",\"recordedAt\":1,\"payload\":{\"a\":\"\xff\"}}",
        br#"{"schemaVersion":1,"sessionId":"s","seq":1,"type":"x","recordedAt":1,"payload":{"a":[1,}}"#,
        br#"{"schemaVersion":1,"sessionId":"s","seq":-1,"type":"x","recordedAt":1,"payload":{}}"#,
    ];
    for line in lines {
        let full = serde_json::from_slice::<PersistedEventRecord>(line)
            .ok()
            .filter(|record| record.session_id == session);
        let dir = temp_dir("light-parse");
        let path = dir.join(TOOL_CALLS_FILE);
        fs::write(&path, [line, b"\n"].concat()).unwrap();
        let light = super::tail_scan::scan_tool_log(&path, session, &[]);
        assert_eq!(
            full.is_some(),
            light.is_ok(),
            "{}",
            String::from_utf8_lossy(line)
        );
        let _ = fs::remove_dir_all(dir);
    }
}
