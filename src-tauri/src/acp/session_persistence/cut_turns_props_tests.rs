//! Property test for turns that the end of the host cuts off, from 662cc6c19 (#842),
//! d88b13948 (#887) and ef2963c4c (#1313), and for the counts of a chat's messages and tools
//! over the same ends, from 0e92c1be7 (#1208) (#3012).

use proptest::prelude::*;
use serde_json::json;

use super::*;

const CHAT: &str = "session-1";

#[derive(Clone, Debug)]
enum Step {
    /// With the turn's number, or without a name.
    Prompt(Option<u8>),
    /// The end of a turn, by its number.
    Complete(Option<u8>),
    /// Of the agent, with this many bytes.
    Text(usize),
    /// What the agent thinks.
    Thought,
    /// Neither a message nor a tool.
    Usage,
    /// Goes to the other log.
    Tool,
    /// The chat goes to another agent.
    Switch,
    /// The user closes the chat; it goes on in the same host.
    Close,
    /// With so many texts of the agent just before it, which are not written yet.
    Shutdown(usize),
    /// The host is gone. Of the chat's metadata it leaves what was saved after this many
    /// events since the start, and of a last record that it was writing, a part.
    Crash {
        saved: prop::sample::Index,
        torn: bool,
        /// The metadata is of a version that counted in another way.
        old: bool,
    },
}

fn step() -> impl Strategy<Value = Step> {
    let turn = || prop::option::weighted(0.8, 0u8..3);
    prop_oneof![
        4 => turn().prop_map(Step::Prompt),
        3 => turn().prop_map(Step::Complete),
        3 => prop_oneof![9 => 1usize..200, 1 => Just(STAMP_BYTES)].prop_map(Step::Text),
        1 => Just(Step::Thought),
        1 => Just(Step::Usage),
        2 => Just(Step::Tool),
        1 => Just(Step::Switch),
        1 => Just(Step::Close),
        2 => (0..4usize).prop_map(Step::Shutdown),
        2 => (any::<prop::sample::Index>(), any::<bool>(), prop::bool::weighted(0.2))
            .prop_map(|(saved, torn, old)| Step::Crash { saved, torn, old }),
    ]
}

/// So much that the host notes how far it has read a log.
const STAMP_BYTES: usize = 1100 * 1024;

fn name(turn: Option<u8>) -> Value {
    turn.map_or(Value::Null, |turn| json!(format!("turn-{turn}")))
}

/// What a log has of a record: its seq, its type, its turn and why that ended.
type Entry = (u64, String, Value, Value);
type Checked = std::result::Result<(), TestCaseError>;

struct Chat {
    root: tempfile::TempDir,
    host: Arc<SessionPersistence>,
    seq: u64,
    /// The log as it should be.
    log: Vec<Entry>,
    /// The turn that is open, by its name.
    open: Option<Value>,
    /// The metadata as it was saved after each event of this host.
    saved: Vec<Vec<u8>>,
}

impl Chat {
    async fn new() -> Self {
        let root = tempfile::tempdir().expect("a folder");
        let host = SessionPersistence::open(root.path().join("store"))
            .await
            .expect("a host");
        let mut chat = Self {
            root,
            host,
            seq: 0,
            log: Vec::new(),
            open: None,
            saved: Vec::new(),
        };
        chat.register().await;
        chat
    }

    async fn register(&mut self) {
        let registration = SessionRegistration {
            session_id: CHAT.to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd: self.root.path().to_path_buf(),
            ..Default::default()
        };
        self.host
            .register_session(registration)
            .await
            .expect("a chat");
        self.saved = vec![self.metadata_bytes()];
    }

    /// As the host does when the user opens the chat again.
    async fn reopen(&mut self) {
        self.host.reopen_writer(CHAT).await.expect("it opens");
        self.saved = vec![self.metadata_bytes()];
    }

    fn file(&self, name: &str) -> PathBuf {
        let key = self.host.metadata(CHAT).expect("the chat").storage_key;
        self.host.inner.root.join(key).join(name)
    }

    fn metadata_bytes(&self) -> Vec<u8> {
        fs::read(self.file(METADATA_FILE)).expect("its metadata")
    }

    async fn send(&mut self, type_: &str, turn: Value, mut payload: Value) {
        self.seq += 1;
        payload["sessionId"] = json!(CHAT);
        // Without a name the key is absent, null or empty.
        match (turn.is_null(), self.seq % 3) {
            (true, 0) => {}
            (true, 1) => payload["turnId"] = json!(""),
            _ => payload["turnId"] = turn.clone(),
        }
        self.log.push((
            self.seq,
            type_.to_string(),
            turn,
            payload["stopReason"].clone(),
        ));
        let record = PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: CHAT.to_string(),
            seq: self.seq,
            type_: type_.to_string(),
            recorded_at: 1_000 + self.seq,
            payload,
        };
        self.host.enqueue_event(record).expect("it is taken");
    }

    /// The host ends the turn that is open, after all there is.
    fn cut(&mut self) {
        if let Some(turn) = self.open.take() {
            self.seq += 1;
            self.log.push((
                self.seq,
                "prompt_complete".to_string(),
                turn,
                json!("interrupted"),
            ));
        }
    }

    /// Both logs as they are on disk: the host's own reads repair what they find.
    fn on_disk(&self) -> Vec<PersistedEventRecord> {
        let mut records: Vec<PersistedEventRecord> = Vec::new();
        for log in [MESSAGES_FILE, TOOL_CALLS_FILE] {
            let text = fs::read_to_string(self.file(log)).unwrap_or_default();
            records.extend(
                text.lines()
                    .map(|line| serde_json::from_str(line).expect("a whole record")),
            );
        }
        records.sort_by_key(|record| record.seq);
        records
    }

    fn check(&self, when: &str) -> Checked {
        let read: Vec<Entry> = self
            .on_disk()
            .into_iter()
            .map(|record| {
                (
                    record.seq,
                    record.type_,
                    match &record.payload["turnId"] {
                        Value::String(turn) if turn.is_empty() => Value::Null,
                        turn => turn.clone(),
                    },
                    record.payload["stopReason"].clone(),
                )
            })
            .collect();
        prop_assert_eq!(&read, &self.log, "{}", when);
        self.check_counts(when, false)
    }

    /// The counts of an open chat are those of its log, and so are any that count as right.
    fn check_counts(&self, when: &str, open: bool) -> Checked {
        let metadata = self.host.metadata(CHAT).expect("the chat");
        if open || metadata.fold_counted {
            let counts = fold_counts(&mut self.on_disk());
            let stored = (
                metadata.message_count,
                metadata.tool_count,
                metadata.fold_open_role.as_deref(),
            );
            prop_assert_eq!(
                stored,
                (
                    counts.message_count,
                    counts.tool_count,
                    counts.state.open_role
                ),
                "{}",
                when
            );
        }
        Ok(())
    }

    /// The next host starts on what this one left. It finishes the turn, once.
    async fn start(&mut self) -> Checked {
        self.cut();
        for when in ["at the start", "at the start after it"] {
            self.host = SessionPersistence::open(self.root.path().join("store"))
                .await
                .expect("a host");
            self.check(when)?;
            let metadata = self.host.metadata(CHAT).expect("the chat");
            prop_assert_eq!(metadata.last_seq, self.seq, "{}", when);
            prop_assert_eq!(metadata.status, PersistedSessionStatus::Closed, "{}", when);
        }
        self.reopen().await;
        Ok(())
    }

    async fn step(&mut self, step: &Step) -> Checked {
        match step {
            Step::Prompt(turn) => {
                self.send("user_prompt", name(*turn), json!({ "content": [] }))
                    .await;
                self.open = Some(name(*turn));
            }
            Step::Complete(turn) => {
                self.send(
                    "prompt_complete",
                    name(*turn),
                    json!({ "stopReason": "end_turn" }),
                )
                .await;
                // A turn without a name ends with any.
                if self
                    .open
                    .as_ref()
                    .is_some_and(|open| open.is_null() || *open == name(*turn))
                {
                    self.open = None;
                }
            }
            Step::Text(bytes) => {
                let text = json!({ "type": "text", "text": "x".repeat(*bytes) });
                self.send(
                    "message_chunk",
                    Value::Null,
                    json!({ "role": "agent", "content": text }),
                )
                .await;
            }
            Step::Thought => {
                let text = json!({ "type": "text", "text": "hm" });
                self.send(
                    "message_chunk",
                    Value::Null,
                    json!({ "role": "thought", "content": text }),
                )
                .await;
            }
            Step::Usage => {
                self.send("usage_update", Value::Null, json!({ "used": 1, "size": 2 }))
                    .await
            }
            Step::Tool => {
                let id = format!("tool-{}", self.seq);
                self.send(
                    "tool_call",
                    Value::Null,
                    json!({ "toolCall": { "toolCallId": id, "kind": "execute", "status": "completed" } }),
                )
                .await;
            }
            Step::Switch => {
                self.send("agent_switch", Value::Null, json!({})).await;
                self.open = None;
            }
            Step::Close => {
                self.host
                    .finalize_session(CHAT, PersistedSessionStatus::Closed)
                    .await
                    .expect("it closes");
                self.check("after the user closed it")?;
                self.reopen().await;
            }
            Step::Shutdown(late) => {
                for _ in 0..*late {
                    let text = json!({ "type": "text", "text": "late" });
                    self.send(
                        "message_chunk",
                        Value::Null,
                        json!({ "role": "agent", "content": text }),
                    )
                    .await;
                }
                self.cut();
                self.host.begin_process_shutdown();
                self.host.shutdown().await.expect("it ends");
                self.check("at the shutdown")?;
                self.start().await?;
            }
            Step::Crash { saved, torn, old } => {
                self.host
                    .flush_session(CHAT)
                    .await
                    .expect("its log is written");
                // Ends the writer, which else goes on for as long as the tests run. What it saves
                // of the chat is put back below.
                self.host
                    .finalize_session(CHAT, PersistedSessionStatus::Closed)
                    .await
                    .expect("its writer ends");
                let (log, metadata) = (self.file(MESSAGES_FILE), self.file(METADATA_FILE));
                let mut saved = self.saved[saved.index(self.saved.len())].clone();
                if *old {
                    let mut fields: Value = serde_json::from_slice(&saved).expect("an object");
                    fields
                        .as_object_mut()
                        .expect("an object")
                        .remove("foldCounted");
                    if fields["lastSeq"] != json!(0) {
                        fields["messageCount"] = json!(1_000);
                    }
                    saved = serde_json::to_vec(&fields).expect("the metadata");
                }
                fs::write(metadata, saved).expect("old metadata");
                if *torn {
                    let mut log = fs::OpenOptions::new()
                        .append(true)
                        .create(true)
                        .open(log)
                        .expect("the log");
                    std::io::Write::write_all(&mut log, b"{\"schemaVersion\":1,\"sess")
                        .expect("a part");
                }
                self.start().await?;
            }
        }
        if self.host.flush_session(CHAT).await.is_ok() {
            self.saved.push(self.metadata_bytes());
        }
        self.check_counts("while it is open", true)
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// However the host ends, a turn that was running gets one end, "interrupted", with its name
    /// and after all else in both logs. No other turn gets one, and later starts add nothing.
    /// The counts of an open chat are always those of its log.
    #[test]
    fn a_turn_that_is_cut_off_ends_once(steps in prop::collection::vec(step(), 1..24)) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        runtime.block_on(async {
            let mut chat = Chat::new().await;
            let mut result = Checked::Ok(());
            for step in steps.iter().chain([&Step::Shutdown(1)]) {
                result = chat.step(step).await;
                if result.is_err() {
                    break;
                }
            }
            // Also after a failure, for its writer.
            let _ = chat.host.shutdown().await;
            result
        })?;
    }
}
