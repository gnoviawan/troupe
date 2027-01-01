//! The log of one chat through everything that happens to it (#3012, from #836 and #1244): a late
//! registration, an agent that is killed, a chat opened again, host restarts and crashes, and clients that
//! read slowly, come back with a cursor or take a snapshot. Whatever the order, each client ends
//! up with the same log as everyone else.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::acp::session_persistence::{
    PersistedEventRecord, PersistedSessionStatus, ReplayTestHook, SessionPersistence, SessionRegistration,
};
use crate::web::ws::{tier_of, SequencedEvent};

const SID: &str = "sess-log";
const CLIENTS: usize = 2;

#[derive(Clone, Debug)]
enum Step {
    /// An event of the agent: text, a tool, or one that is never written to the log.
    Emit(&'static str),
    /// The host's own record.
    HostRecord,
    Register,
    /// The agent is killed or the chat closed: its writer stops.
    Kill,
    /// The chat is opened again.
    Reopen,
    /// The host stops as it should and starts again.
    Restart,
    /// The host is killed. The last events, this many, reached the clients and not the disk.
    Crash(usize),
    /// A client takes what waits for it.
    Read(usize),
    /// A client loses its connection and comes back with its cursor.
    Reconnect(usize),
}

fn a_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => Just(Step::Emit("message_chunk")),
        4 => Just(Step::Emit("tool_call")),
        2 => Just(Step::Emit("agent_working")),
        1 => Just(Step::HostRecord),
        3 => Just(Step::Register),
        2 => Just(Step::Kill),
        2 => Just(Step::Reopen),
        2 => Just(Step::Restart),
        2 => (0..3usize).prop_map(Step::Crash),
        4 => (0..CLIENTS).prop_map(Step::Read),
        3 => (0..CLIENTS).prop_map(Step::Reconnect),
    ]
}

/// What a client knows, as `apps/rune/crates/client/src/cursor.rs` keeps it.
#[derive(Default)]
struct Client {
    live: Option<(ClientId, EventStream, CancellationToken)>,
    epoch: Option<String>,
    last: u64,
    head: u64,
    known: BTreeMap<u64, String>,
}

struct World {
    root: PathBuf,
    ring: usize,
    queue: usize,
    persistence: Arc<SessionPersistence>,
    relay: Arc<WsRelaySink>,
    clients: Vec<Client>,
    count: usize,
    registered: bool,
    /// Events were published that may not be on disk yet.
    unsaved: bool,
    /// What each seq of the log is, and whether it has to be written to it.
    truth: BTreeMap<u64, (String, bool)>,
}

fn text_of(type_: &str, payload: &serde_json::Value) -> String {
    let text = ["/text", "/title", "/toolCall/title"].iter().find_map(|at| payload.pointer(at)?.as_str());
    text.map_or_else(|| format!("({type_})"), str::to_owned)
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

async fn start(root: &std::path::Path, ring: usize, queue: usize) -> (Arc<SessionPersistence>, Arc<WsRelaySink>) {
    let persistence = SessionPersistence::open(root.join("sessions")).await.unwrap();
    let mut relay = WsRelaySink::with_persistence(ring, persistence.clone());
    relay.client_queue_capacity = queue;
    (persistence, Arc::new(relay))
}

impl World {
    async fn new(ring: usize, queue: usize) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("troupe-relay-log-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let root = std::env::temp_dir().join(name);
        std::fs::create_dir_all(root.join("cwd")).unwrap();
        let (persistence, relay) = start(&root, ring, queue).await;
        let clients = (0..CLIENTS).map(|_| Client::default()).collect();
        World { root, ring, queue, persistence, relay, clients, count: 0, registered: false, unsaved: false, truth: BTreeMap::new() }
    }

    fn numbered(&mut self, seq: u64, text: String, durable: bool) -> Result<(), TestCaseError> {
        let head = self.truth.last_key_value().map_or(0, |(seq, _)| *seq);
        prop_assert!(seq > head, "{} got number {}, but {} is taken: {:?}", text, seq, head, self.truth);
        self.truth.insert(seq, (text, durable));
        self.unsaved = true;
        Ok(())
    }

    /// The log as it is on disk.
    async fn on_disk(&self) -> BTreeMap<u64, String> {
        if !self.registered {
            return BTreeMap::new();
        }
        self.persistence.flush_session(SID).await.unwrap();
        let records = self.persistence.replay_after(SID, 0).unwrap();
        let count = records.len();
        let log: BTreeMap<_, _> = records.into_iter().map(|r| (r.seq, text_of(&r.type_, &r.payload))).collect();
        assert_eq!(log.len(), count, "a number is in the log twice");
        log
    }

    async fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Emit(type_) => {
                self.count += 1;
                let text = format!("{type_} {}", self.count);
                let payload = json!({ "sessionId": SID, "text": text, "toolCall": { "toolCallId": text, "title": text } });
                let event = self.relay.publish(SID, type_, payload, tier_of(type_));
                self.numbered(event.seq, text, *type_ != "agent_working")?;
            }
            Step::HostRecord => {
                self.count += 1;
                let text = format!("title {}", self.count);
                let payload = json!({ "sessionId": SID, "title": text });
                if let Ok(event) = self.relay.record_host_event(SID, "local_title_generated", payload) {
                    self.numbered(event.seq, text, true)?;
                    prop_assert!(self.on_disk().await.contains_key(&event.seq), "the host was told that it is kept");
                }
            }
            Step::Register if !self.registered => {
                let registration = SessionRegistration { session_id: SID.into(), cwd: self.root.join("cwd"), ..Default::default() };
                self.persistence.register_session(registration).await.unwrap();
                self.relay.note_session_registered_inherent(SID);
                self.registered = true;
                let disk = self.on_disk().await;
                for (seq, (text, durable)) in &self.truth {
                    prop_assert!(!durable || disk.contains_key(seq), "{} {} waited for the registration", seq, text);
                }
            }
            Step::Kill if self.registered => {
                // Fails when it has no writer, as after a restart.
                let _ = self.persistence.finalize_session(SID, PersistedSessionStatus::Closed).await;
            }
            Step::Reopen if self.registered => {
                self.persistence.reopen_writer(SID).await.unwrap();
            }
            Step::Restart if self.registered => {
                self.persistence.begin_process_shutdown();
                self.persistence.shutdown().await.unwrap();
                self.restart().await?;
            }
            Step::Crash(lost) if self.registered => self.crash(*lost).await?,
            Step::Read(client) => self.read(*client).await?,
            Step::Reconnect(client) => {
                if let Some((id, ..)) = self.clients[*client].live.take() {
                    self.relay.unregister_client(id);
                }
                self.connect(*client).await?;
            }
            Step::Register | Step::Kill | Step::Reopen | Step::Restart | Step::Crash(_) => {}
        }
        super::subs_props_tests::mirrored(&self.relay)?;
        Ok(())
    }

    async fn crash(&mut self, lost: usize) -> Result<(), TestCaseError> {
        // Only for what was published: right after a reopen the disk is as that left it.
        if std::mem::take(&mut self.unsaved) {
            let _ = self.persistence.flush_session(SID).await;
        }
        // Without a writer the mark of a late event is on disk before the next one.
        let writes = self.persistence.metadata(SID).unwrap().status == PersistedSessionStatus::Active;
        let lost = if writes { lost } else { 0 };
        // The disk as it is before the last events: what a killed host leaves.
        let (from, to) = (self.root.join("sessions"), self.root.join("left"));
        copy_dir(&from, &to);
        for _ in 0..lost {
            Box::pin(self.step(&Step::Emit("message_chunk"))).await?;
        }
        for at in 0..CLIENTS {
            self.read(at).await?;
        }
        let _ = self.persistence.shutdown().await;
        std::fs::remove_dir_all(&from).unwrap();
        std::fs::rename(&to, &from).unwrap();
        self.restart().await
    }

    /// The host has stopped: a new one starts on what is on disk.
    async fn restart(&mut self) -> Result<(), TestCaseError> {
        let epoch = self.persistence.log_epoch(SID);
        for client in &mut self.clients {
            client.live = None;
        }
        (self.persistence, self.relay) = start(&self.root, self.ring, self.queue).await;
        let disk = self.on_disk().await;
        // Another epoch is another log: its numbers may mean something else.
        if self.persistence.log_epoch(SID) != epoch {
            self.truth.clear();
        }
        for (seq, text) in &disk {
            let was = self.truth.get(seq).map(|(text, _)| text);
            prop_assert!(was.is_none_or(|was| was == text), "{} is {} on disk and was {:?}", seq, text, was);
        }
        for (seq, text) in disk {
            self.truth.insert(seq, (text, true));
        }
        Ok(())
    }

    async fn connect(&mut self, at: usize) -> Result<(), TestCaseError> {
        if !self.registered {
            return Ok(());
        }
        if let Some(epoch) = self.clients[at].epoch.clone() {
            let closing = CancellationToken::new();
            let (id, stream, result, head) =
                self.relay.subscribe(SID, Some(self.clients[at].last), Some(&epoch), &closing).await;
            match (result, head) {
                (ReplayResult::Ok(_), Some(head)) => {
                    let client = &mut self.clients[at];
                    prop_assert_eq!(&head.log_epoch, &epoch);
                    client.head = head.head_seq;
                    client.live = Some((id, stream, closing));
                    return Ok(());
                }
                (result, _) => prop_assert_eq!(result, ReplayResult::Stale),
            }
        }
        self.snapshot(at).await
    }

    async fn snapshot(&mut self, at: usize) -> Result<(), TestCaseError> {
        if let Some((id, ..)) = self.clients[at].live.take() {
            self.relay.unregister_client(id);
        }
        let closing = CancellationToken::new();
        let (id, stream, events, head) = self.relay.subscribe_snapshot(SID, &closing).await.unwrap();
        self.clients[at] = Client {
            live: Some((id, stream, closing)),
            epoch: Some(head.log_epoch),
            last: head.head_seq,
            head: head.head_seq,
            known: events.into_iter().map(|e| (e.seq, text_of(&e.type_, &e.payload))).collect(),
        };
        Ok(())
    }

    async fn read(&mut self, at: usize) -> Result<(), TestCaseError> {
        for _ in 0..100 {
            let client = &mut self.clients[at];
            let Some((_, stream, _)) = &mut client.live else { return self.connect(at).await };
            match stream.try_recv() {
                Ok(StreamItem::Event(event)) => {
                    prop_assert!(event.seq > client.last, "{} came again, after {}", event.seq, client.last);
                    if event.seq > client.head.max(client.last) + 1 {
                        // A hole in what came live: the log is read again.
                        self.snapshot(at).await?;
                        continue;
                    }
                    client.last = event.seq;
                    client.known.insert(event.seq, text_of(&event.type_, &event.payload));
                }
                Ok(StreamItem::Gap(_)) => self.snapshot(at).await?,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => return Ok(()),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => client.live = None,
            }
        }
        prop_assert!(false, "client {} never catches up", at);
        Ok(())
    }

    async fn run(&mut self, steps: &[Step]) -> Result<(), TestCaseError> {
        for step in steps {
            self.step(step).await?;
        }
        self.check().await?;
        // Opened again, everything that has to be in the log is, with the next event.
        self.step(&Step::Reopen).await?;
        self.step(&Step::Emit("message_chunk")).await?;
        for (seq, text) in self.on_disk().await {
            prop_assert_eq!(self.truth.get(&seq).map(|(text, _)| text), Some(&text));
        }
        let disk = self.on_disk().await;
        for (seq, (text, durable)) in &self.truth {
            prop_assert!(!self.registered || !durable || disk.contains_key(seq), "{} {} is not in the log", seq, text);
        }
        let waiting = self.relay.pre_registration_events.lock();
        prop_assert!(!self.registered || waiting.is_empty(), "written events are still kept");
        Ok(())
    }

    /// Stops the writer, which would wait for ever for its next record.
    async fn end(self) {
        let _ = self.persistence.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.root);
    }

    /// Everyone read what waits: they all know the log.
    async fn check(&mut self) -> Result<(), TestCaseError> {
        if !self.registered {
            return Ok(());
        }
        for at in 0..CLIENTS {
            for _ in 0..3 {
                self.read(at).await?;
            }
            for (seq, text) in &self.clients[at].known {
                prop_assert_eq!(self.truth.get(seq).map(|(text, _)| text), Some(text), "client {} at {}", at, seq);
            }
            for (seq, (text, durable)) in &self.truth {
                prop_assert!(!durable || self.clients[at].known.contains_key(seq), "client {} never got {} {}", at, seq, text);
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn every_client_ends_up_with_the_same_log(
        ring in 1..6usize,
        queue in 1..5usize,
        steps in prop::collection::vec(a_step(), 1..40),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let mut world = World::new(ring, queue).await;
            let result = world.run(&steps).await;
            world.end().await;
            result
        })?;
    }
}

/// A chat with events, whose agent is killed, and one more event after that.
async fn killed_chat_with_a_late_event() -> World {
    let mut world = World::new(1, 4).await;
    let late = [Step::Register, Step::Emit("message_chunk"), Step::Kill, Step::Emit("message_chunk"), Step::Emit("agent_working")];
    for step in &late {
        world.step(step).await.unwrap();
    }
    world
}

#[tokio::test]
async fn a_client_that_opens_a_killed_chat_gets_its_late_event() {
    let mut world = killed_chat_with_a_late_event().await;
    world.snapshot(0).await.unwrap();
    assert_eq!(world.clients[0].known.get(&2).map(String::as_str), Some("message_chunk 2"));

    // As the log on disk has it: a tool's input is not kept there.
    let input = json!({ "secret": "s" });
    let payload = json!({ "sessionId": SID, "toolCall": { "toolCallId": "t", "title": "t", "rawInput": input, "status": "completed" } });
    let seq = world.relay.publish(SID, "tool_call", payload, tier_of("tool_call")).seq;
    let shown = |events: &[SequencedEvent]| events.iter().find(|event| event.seq == seq).map(|event| event.payload.clone());
    let (_, _, waiting, _) = world.relay.subscribe_snapshot(SID, &CancellationToken::new()).await.unwrap();
    let before = shown(&waiting).expect("the snapshot has the tool");

    let epoch = world.persistence.log_epoch(SID).unwrap();
    let (_, mut stream, result, _) = world.relay.subscribe(SID, Some(1), Some(&epoch), &CancellationToken::new()).await;
    assert!(matches!(result, ReplayResult::Ok(_)));
    let Ok(StreamItem::Event(event)) = stream.try_recv() else { panic!("nothing is replayed") };
    assert_eq!((event.seq, text_of(&event.type_, &event.payload).as_str()), (2, "message_chunk 2"));

    world.persistence.reopen_writer(SID).await.unwrap();
    world.relay.publish(SID, "message_chunk", json!({ "sessionId": SID, "text": "next" }), tier_of("message_chunk"));
    let (_, _, written, _) = world.relay.subscribe_snapshot(SID, &CancellationToken::new()).await.unwrap();
    assert_eq!(shown(&written), Some(before), "the same as once it is written");
    world.end().await;
}

#[tokio::test]
async fn a_late_event_the_restart_loses_does_not_leave_its_number_to_another() {
    let mut world = World::new(4, 4).await;
    for step in [Step::Register, Step::Emit("message_chunk"), Step::Kill, Step::Reconnect(0), Step::Emit("message_chunk"), Step::Read(0)] {
        world.step(&step).await.unwrap();
    }
    assert_eq!(world.clients[0].last, 2, "the client has the late event");
    // The new host writes another event, which gets the lost one's number.
    for step in [Step::Restart, Step::Reopen, Step::Emit("message_chunk"), Step::Read(0)] {
        world.step(&step).await.unwrap();
    }
    assert_eq!(world.truth.get(&2).map(|(text, _)| text.as_str()), Some("message_chunk 3"));
    assert_eq!(world.clients[0].known.get(&2).map(String::as_str), Some("message_chunk 3"), "the client has it too");
    world.end().await;
}

/// A client that opens the chat has read the disk when the late event is written, and one that
/// comes back with a cursor too: both have it from before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_event_that_is_written_while_a_client_reads_the_log_is_not_missed() {
    for cursor in [None, Some(1)] {
        let world = killed_chat_with_a_late_event().await;
        let (entered, disk_was_read) = std::sync::mpsc::channel();
        let hook = ReplayTestHook::new(entered);
        world.persistence.set_replay_test_hook(Arc::clone(&hook));
        let relay = Arc::clone(&world.relay);
        let client = tokio::spawn(async move {
            let closing = CancellationToken::new();
            match cursor {
                None => relay.subscribe_snapshot(SID, &closing).await.unwrap().2.iter().map(|event| event.seq).collect(),
                Some(_) => {
                    let (_, mut stream, _, head) = relay.subscribe(SID, cursor, None, &closing).await;
                    assert!(head.is_some());
                    let mut seqs = Vec::new();
                    while let Ok(StreamItem::Event(event)) = stream.try_recv() {
                        seqs.push(event.seq);
                    }
                    seqs
                }
            }
        });
        let wait = std::time::Duration::from_secs(20);
        tokio::task::spawn_blocking(move || disk_was_read.recv_timeout(wait).expect("the disk is read")).await.unwrap();
        world.persistence.reopen_writer(SID).await.unwrap();
        world.relay.publish(SID, "message_chunk", json!({ "sessionId": SID, "text": "next" }), tier_of("message_chunk"));
        hook.release();
        let seqs: Vec<u64> = client.await.unwrap();
        assert!(seqs.contains(&2), "{cursor:?} got {seqs:?}");
        world.end().await;
    }
}

/// Between a flush taking the late event and the writer having it, readers still find it and no
/// other flush can take it: the writer stops at a number it already has.
#[tokio::test]
async fn an_event_on_its_way_to_the_writer_is_seen_and_not_taken_twice() {
    let world = killed_chat_with_a_late_event().await;
    let seqs = |records: Vec<PersistedEventRecord>| records.iter().map(|record| record.seq).collect::<Vec<_>>();
    assert_eq!(seqs(world.relay.claim_waiting(SID)), [2]);
    assert!(world.relay.claim_waiting(SID).is_empty(), "a second flush does not get it");
    let (_, _, events, _) = world.relay.subscribe_snapshot(SID, &CancellationToken::new()).await.unwrap();
    assert_eq!(events.iter().map(|event| event.seq).collect::<Vec<_>>(), [1, 2]);
    world.end().await;
}

#[tokio::test]
async fn a_new_chat_with_a_deleted_ones_id_does_not_get_its_late_event() {
    let mut world = killed_chat_with_a_late_event().await;
    world.persistence.delete_session(SID).await.unwrap();
    world.relay.forget_session(SID).await;
    world.registered = false;
    world.truth.clear();
    world.step(&Step::Register).await.unwrap();
    let (_, _, events, head) = world.relay.subscribe_snapshot(SID, &CancellationToken::new()).await.unwrap();
    assert!(events.is_empty() && head.head_seq == 0, "{events:?}");
    world.end().await;
}

/// While the writer has yet to come to its close, an event arrives. It is not queued behind the
/// close, where no one would write it: it waits, and marks the log.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_during_the_close_of_the_writer_is_kept() {
    let mut world = World::new(1, 4).await;
    world.step(&Step::Register).await.unwrap();
    world.step(&Step::Emit("message_chunk")).await.unwrap();
    world.persistence.flush_session(SID).await.unwrap();
    let (entered, reached) = std::sync::mpsc::channel();
    let gate = ReplayTestHook::new(entered);
    world.persistence.set_writer_gate_test_hook(Arc::clone(&gate));
    let persistence = Arc::clone(&world.persistence);
    let close = tokio::spawn(async move { persistence.finalize_session(SID, PersistedSessionStatus::Closed).await });
    let wait = std::time::Duration::from_secs(20);
    tokio::task::spawn_blocking(move || reached.recv_timeout(wait).expect("the writer closes")).await.unwrap();
    world.step(&Step::Emit("message_chunk")).await.unwrap();
    world.step(&Step::Emit("agent_working")).await.unwrap();
    gate.release();
    close.await.unwrap().unwrap();

    world.check().await.unwrap();
    let epoch = world.persistence.log_epoch(SID);
    let reopened = SessionPersistence::open(world.root.join("sessions")).await.unwrap();
    assert_ne!(reopened.log_epoch(SID), epoch, "the mark is on disk, so a restart starts a new log");
    world.step(&Step::Reopen).await.unwrap();
    world.step(&Step::Emit("message_chunk")).await.unwrap();
    assert!(world.on_disk().await.contains_key(&2), "written once the chat is open again");
    world.end().await;
}

/// The host learns of the chat later, from the agent's own list, and gets no writer for it.
#[tokio::test]
async fn an_event_from_before_the_chat_was_found_marks_its_log() {
    let mut world = World::new(4, 4).await;
    world.step(&Step::Emit("message_chunk")).await.unwrap();
    let registration = SessionRegistration { session_id: SID.into(), cwd: world.root.join("cwd"), ..Default::default() };
    world.persistence.register_discovered_session(registration, None, None).await.unwrap();
    world.relay.note_session_registered_inherent(SID);
    assert!(world.persistence.metadata(SID).unwrap().head_ahead_of_durable);
    world.end().await;
}

fn metadata_file(world: &World) -> PathBuf {
    let storage_key = world.persistence.metadata(SID).unwrap().storage_key;
    world.root.join("sessions").join(storage_key).join("metadata.json")
}

fn read_json(file: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

/// A start that finds the chat active knows that the host crashed.
#[tokio::test]
async fn a_chat_with_a_writer_is_active_on_disk_before_its_first_event() {
    let mut world = World::new(4, 4).await;
    world.step(&Step::Register).await.unwrap();
    let file = metadata_file(&world);
    for (step, status) in [(Step::Kill, "closed"), (Step::Reopen, "active"), (Step::Kill, "closed")] {
        world.step(&step).await.unwrap();
        assert_eq!(read_json(&file)["status"], json!(status), "{step:?}");
    }
    world.end().await;
}

/// The disk fails while the writer closes, and works again after: the next event without a writer
/// writes the mark that is missing.
#[tokio::test]
async fn a_mark_the_disk_refused_is_written_with_the_next_event() {
    let mut world = World::new(4, 4).await;
    world.step(&Step::Register).await.unwrap();
    world.persistence.flush_session(SID).await.unwrap();
    let file = metadata_file(&world);
    let before = std::fs::read(&file).unwrap();
    // A folder in the file's place: nothing can be written there.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    world.step(&Step::Emit("agent_working")).await.unwrap();
    world.step(&Step::Kill).await.unwrap();
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, before).unwrap();
    assert!(read_json(&file).get("headAheadOfDurable").is_none());
    world.step(&Step::Emit("agent_working")).await.unwrap();
    assert_eq!(read_json(&file)["headAheadOfDurable"], json!(true));
    world.end().await;
}

/// A reopen that can't start leaves the chat closed on disk, with its mark.
#[cfg(unix)]
#[tokio::test]
async fn a_reopen_that_fails_leaves_the_chat_as_it_was() {
    let mut world = World::new(4, 4).await;
    for step in [Step::Register, Step::Emit("message_chunk"), Step::Kill, Step::Emit("message_chunk")] {
        world.step(&step).await.unwrap();
    }
    let file = metadata_file(&world);
    // The metadata can be written, and then the log can't be made: a link to nothing is there.
    let log = file.with_file_name("messages.jsonl");
    std::fs::remove_file(&log).unwrap();
    std::os::unix::fs::symlink(file.with_file_name("nothing"), &log).unwrap();
    let reopened = world.persistence.reopen_writer(SID).await;
    let left = read_json(&file);
    assert!(reopened.is_err(), "the reopen fails");
    assert_eq!((&left["status"], &left["headAheadOfDurable"]), (&json!("closed"), &json!(true)));
    world.end().await;
}
