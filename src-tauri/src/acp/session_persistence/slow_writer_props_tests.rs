//! Property test for a chat's writer that falls behind, from e1c86742d (#889) (#3012).

use proptest::prelude::*;
use serde_json::json;

use super::*;

const CHAT: &str = "session-1";

type Checked = std::result::Result<(), TestCaseError>;

#[derive(Clone, Debug)]
enum Step {
    /// So many events at once; every so many of them goes to the tool log.
    Burst(usize, u64),
    /// The writer stands still, as on a slow disk.
    Hold,
    GoOn,
    /// Waits for all that was sent.
    Flush,
    /// The chat is closed and opened again. Its writer goes on only after the close was asked for.
    Close,
}

fn step() -> impl Strategy<Value = Step> {
    // Around the writer's queue, so that the rest has to wait elsewhere.
    let burst = prop_oneof![
        3 => 1usize..20,
        2 => WRITER_CAPACITY - 3..WRITER_CAPACITY + 80,
    ];
    prop_oneof![
        5 => (burst, 1u64..5).prop_map(|(count, tools)| Step::Burst(count, tools)),
        3 => Just(Step::Hold),
        2 => Just(Step::GoOn),
        1 => Just(Step::Flush),
        1 => Just(Step::Close),
    ]
}

struct Chat {
    root: tempfile::TempDir,
    host: Arc<SessionPersistence>,
    /// Holds the writer until it is released.
    gate: Option<Arc<WriterGate>>,
    seq: u64,
    /// What the host took, by log.
    messages: Vec<u64>,
    tools: Vec<u64>,
}

impl Chat {
    async fn new() -> Self {
        let root = tempfile::tempdir().expect("a folder");
        let host = SessionPersistence::open(root.path().join("store"))
            .await
            .expect("a host");
        host.register_session(SessionRegistration {
            session_id: CHAT.to_string(),
            stable_agent_namespace: Some("config:one".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("project-1".to_string()),
            cwd: root.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .expect("a chat");
        Self {
            root,
            host,
            gate: None,
            seq: 0,
            messages: Vec::new(),
            tools: Vec::new(),
        }
    }

    fn send(&mut self, tool: bool) {
        self.seq += 1;
        let (type_, payload) = if tool {
            let call = json!({ "toolCallId": format!("tool-{}", self.seq), "status": "completed" });
            self.tools.push(self.seq);
            ("tool_call", json!({ "sessionId": CHAT, "toolCall": call }))
        } else {
            let text = json!({ "type": "text", "text": "x" });
            self.messages.push(self.seq);
            (
                "message_chunk",
                json!({ "sessionId": CHAT, "role": "agent", "content": text }),
            )
        };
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

    fn go_on(&mut self) {
        if let Some(gate) = self.gate.take() {
            gate.release();
        }
    }

    /// Each log has all of its events, once and in order.
    fn check(&self, when: &str) -> Checked {
        let key = self.host.metadata(CHAT).expect("the chat").storage_key;
        let dir = self.root.path().join("store").join(key);
        for (log, sent) in [
            (MESSAGES_FILE, &self.messages),
            (TOOL_CALLS_FILE, &self.tools),
        ] {
            let written: Vec<u64> = fs::read_to_string(dir.join(log))
                .unwrap_or_default()
                .lines()
                .map(|line| {
                    let record: PersistedEventRecord =
                        serde_json::from_str(line).expect("a whole record");
                    record.seq
                })
                .collect();
            // The first difference says more than two long lists.
            let differs = (0..written.len().max(sent.len()))
                .find(|at| written.get(*at) != sent.get(*at))
                .map(|at| (at, written.get(at), sent.get(at)));
            prop_assert_eq!(differs, None, "{} {}: (at, written, sent)", log, when);
        }
        Ok(())
    }

    async fn step(&mut self, step: &Step) -> Checked {
        match step {
            Step::Burst(count, tools) => {
                for _ in 0..*count {
                    self.send(self.seq.is_multiple_of(*tools));
                }
            }
            Step::Hold => {
                self.go_on();
                let (entered, _) = tokio::sync::oneshot::channel();
                let gate = WriterGate::new(entered);
                self.host.set_writer_gate(Arc::clone(&gate));
                self.gate = Some(gate);
            }
            Step::GoOn => self.go_on(),
            Step::Flush => {
                self.go_on();
                self.host.flush_session(CHAT).await.expect("all is written");
                self.check("after a flush")?;
            }
            Step::Close => {
                let host = Arc::clone(&self.host);
                let close = host.finalize_session(CHAT, PersistedSessionStatus::Closed);
                let (closed, ()) = tokio::join!(close, async { self.go_on() });
                closed.expect("it closes");
                self.check("after a close")?;
                self.host.reopen_writer(CHAT).await.expect("it opens");
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    /// However far its writer is behind, a chat's logs get every event that the host took, once
    /// and in order, before a flush or a close is done.
    #[test]
    fn a_slow_writer_loses_nothing(steps in prop::collection::vec(step(), 1..16)) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let mut chat = Chat::new().await;
            let mut result = Checked::Ok(());
            for step in steps.iter().chain([&Step::Flush]) {
                result = chat.step(step).await;
                if result.is_err() {
                    break;
                }
            }
            // Also after a failure, for its writer.
            chat.go_on();
            let _ = chat.host.shutdown().await;
            result
        })?;
    }
}
