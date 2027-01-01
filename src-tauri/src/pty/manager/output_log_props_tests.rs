//! What a terminal printed, as a client gets it: the end of it from the log, the rest live. The
//! rule: each byte arrives once and in order, and where some are missing the client is told. If it
//! broke, a terminal would come back with a piece of its output twice, or without one and no word
//! about it.

use std::sync::LazyLock;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use tokio::sync::broadcast::{error::TryRecvError, Receiver};

use super::*;
use crate::pty::session_protocol::gate_test_support::silent_terminal;

const CLIENTS: usize = 3;
/// `MAX_CHUNK` once a large batch goes out in pieces; until then a length like any other.
const PIECE: usize = 64 * 1024;

#[derive(Clone, Copy, Debug)]
enum How {
    /// With the cursor the client has.
    Own,
    /// As a client that has nothing.
    Start,
    /// With a cursor of another terminal's log.
    Foreign,
    /// With a cursor this much above the head.
    Ahead(u64),
}

#[derive(Clone, Debug)]
enum Step {
    Print(usize),
    Attach(usize, How),
    /// The client takes what waits for it.
    Read(usize),
    Leave(usize),
}

fn step() -> impl Strategy<Value = Step> {
    let around = |len: usize| (len - 1..=len + 1).prop_map(Step::Print);
    let how = prop_oneof![5 => Just(How::Own), 2 => Just(How::Start), 1 => Just(How::Foreign), 1 => (1..4u64).prop_map(How::Ahead)];
    prop_oneof![
        8 => (1..200usize).prop_map(Step::Print),
        2 => around(PIECE),
        1 => around(SCROLLBACK_CAP),
        1 => Just(Step::Print(3 * SCROLLBACK_CAP)),
        6 => (0..CLIENTS, how).prop_map(|(client, how)| Step::Attach(client, how)),
        4 => (0..CLIENTS).prop_map(Step::Read),
        2 => (0..CLIENTS).prop_map(Step::Leave),
    ]
}

/// Bytes that count up modulo 251, so that a piece in the wrong place shows.
fn output(from: usize, len: usize) -> &'static [u8] {
    static BYTES: LazyLock<Vec<u8>> = LazyLock::new(|| (0..3 * SCROLLBACK_CAP + 251).map(|n| (n % 251) as u8).collect());
    &BYTES[from % 251..][..len]
}

/// One batch of the flusher; it returns when the batch is out.
fn publish(instance: &TerminalInstance, batch: &[u8]) {
    PtyManager::flusher_loop(
        Arc::new(Mutex::new(batch.to_vec())),
        Arc::new(Condvar::new()),
        Arc::new(AtomicBool::new(true)),
        instance.broadcast_tx.clone(),
        instance.output_log.clone(),
        instance.output_log_bytes.clone(),
        instance.next_output_seq.clone(),
        None,
        "output-log-test".to_string(),
    );
}

/// As `apps/rune/crates/client/src/terminal.rs` keeps it.
#[derive(Default)]
struct Client {
    live: Option<Receiver<TerminalOutputChunk>>,
    epoch: Option<String>,
    last: u64,
    /// What it shows since the last gap, and where in the output that begins.
    shown: Vec<u8>,
    from: usize,
}

impl Client {
    fn take(&mut self, chunk: &TerminalOutputChunk) -> Result<(), TestCaseError> {
        if chunk.seq > self.last {
            prop_assert_eq!(chunk.seq, self.last + 1, "output is missing, and no one said so");
            self.shown.extend_from_slice(&chunk.data);
            self.last = chunk.seq;
        }
        Ok(())
    }
}

struct World {
    instance: Arc<TerminalInstance>,
    all: Vec<u8>,
    /// Where in the output the chunk with each seq ends; seq 0 is before the first.
    ends: Vec<usize>,
    /// Someone who is there from the start.
    witness: Receiver<TerminalOutputChunk>,
    clients: Vec<Client>,
}

impl World {
    fn print(&mut self, len: usize) -> Result<(), TestCaseError> {
        let batch = output(self.all.len(), len);
        publish(&self.instance, batch);
        let mut sent = Vec::new();
        while let Ok(chunk) = self.witness.try_recv() {
            prop_assert_eq!(chunk.seq, self.ends.len() as u64, "the numbers count up");
            sent.extend_from_slice(&chunk.data);
            self.ends.push(self.all.len() + sent.len());
        }
        prop_assert!(sent == batch, "{} bytes printed, {} sent, or others", len, sent.len());
        self.all.extend_from_slice(batch);

        let log = self.instance.output_log.read();
        let kept: usize = log.iter().map(|chunk| chunk.data.len()).sum();
        prop_assert_eq!(kept, self.instance.output_log_bytes.load(Ordering::Relaxed));
        prop_assert!(kept <= SCROLLBACK_CAP, "{} bytes are kept", kept);
        let head = self.ends.len() as u64 - 1;
        prop_assert_eq!(self.instance.next_output_seq.load(Ordering::Relaxed), head);
        let seqs: Vec<u64> = log.iter().map(|chunk| chunk.seq).collect();
        prop_assert_eq!(seqs, (head + 1 - log.len() as u64..=head).collect::<Vec<_>>());
        let mut at = self.all.len() - kept;
        for chunk in log.iter() {
            prop_assert!(self.all[at..].starts_with(&chunk.data), "chunk {} is not what was printed", chunk.seq);
            at += chunk.data.len();
        }
        Ok(())
    }

    fn attach(&mut self, client: usize, how: How) -> Result<(), TestCaseError> {
        let head = self.ends.len() as u64 - 1;
        let client = &mut self.clients[client];
        let (cursor, epoch) = match how {
            How::Own => (client.last, client.epoch.clone()),
            How::Start => (0, None),
            How::Foreign => (client.last, Some("another-log".to_string())),
            How::Ahead(by) => (head + by, Some(self.instance.log_epoch.clone())),
        };
        let replay = self.instance.subscribe_from(cursor, epoch.as_deref());
        prop_assert_eq!(replay.reset, matches!(how, How::Foreign | How::Ahead(_)), "{:?}", how);
        prop_assert_eq!(replay.latest_seq, head);
        prop_assert_eq!(&replay.log_epoch, &self.instance.log_epoch);
        if !matches!(how, How::Own) {
            *client = Client::default();
        }
        // Told exactly when a byte after the cursor is no longer in the log.
        let first_kept = self.all.len() - self.instance.output_log_bytes.load(Ordering::Relaxed);
        prop_assert_eq!(replay.gap, self.ends[client.last as usize] < first_kept, "{:?} at {} of {}", how, client.last, head);
        if replay.gap {
            client.shown.clear();
            client.from = first_kept;
            client.last = replay.chunks.first().map_or(head, |chunk| chunk.seq - 1);
        }
        for chunk in &replay.chunks {
            client.take(chunk)?;
        }
        client.epoch = Some(replay.log_epoch);
        client.live = Some(replay.receiver);
        prop_assert!(client.shown == self.all[client.from..], "after {:?} a client doesn't show the output", how);
        Ok(())
    }

    fn read(&mut self, client: usize) -> Result<(), TestCaseError> {
        let client = &mut self.clients[client];
        let Some(mut live) = client.live.take() else { return Ok(()) };
        loop {
            match live.try_recv() {
                Ok(chunk) => client.take(&chunk)?,
                Err(error) => {
                    prop_assert_eq!(error, TryRecvError::Empty);
                    break;
                }
            }
        }
        client.live = Some(live);
        prop_assert!(client.shown == self.all[client.from..], "a client doesn't show what was printed since it came");
        Ok(())
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Print(len) => self.print(*len),
            Step::Attach(client, how) => self.attach(*client, *how),
            Step::Read(client) => self.read(*client),
            Step::Leave(client) => {
                self.clients[*client].live = None;
                Ok(())
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn a_client_gets_each_byte_of_a_terminal_once_or_is_told_of_the_gap(steps in prop::collection::vec(step(), 1..30)) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let manager = crate::web::test_pty_manager();
            let (spawned, _keep_alive) = silent_terminal(&manager).await;
            let instance = manager.get(&spawned.info.id).unwrap();
            let witness = instance.broadcast_tx.subscribe();
            let clients = (0..CLIENTS).map(|_| Client::default()).collect();
            let mut world = World { instance, all: Vec::new(), ends: vec![0], witness, clients };
            for step in &steps {
                world.step(step)?;
            }
            // Everyone comes back once more, with what they had.
            for client in 0..CLIENTS {
                world.read(client)?;
                world.attach(client, How::Own)?;
            }
            Ok::<_, TestCaseError>(())
        })?;
    }
}

/// The steps above come one after another. Here the terminal prints while a client attaches: what
/// is printed in that moment is in the replay or comes live.
#[test]
fn nothing_is_lost_between_the_log_and_the_live_output() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let manager = crate::web::test_pty_manager();
    let (spawned, _keep_alive) = runtime.block_on(silent_terminal(&manager));
    let instance = manager.get(&spawned.info.id).unwrap();
    let stop = AtomicBool::new(false);
    let lost = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Acquire) {
                publish(&instance, b"x");
            }
        });
        let mut lost = Vec::new();
        for _ in 0..500 {
            let mut replay = instance.subscribe_from(instance.next_output_seq.load(Ordering::Relaxed), Some(&instance.log_epoch));
            // Lagged: this thread had to wait for long, and says nothing about the attach.
            if let Ok(live) = replay.receiver.blocking_recv() {
                if live.seq > replay.latest_seq + 1 {
                    lost.push((replay.latest_seq, live.seq));
                }
            }
        }
        stop.store(true, Ordering::Release);
        lost
    });
    assert!(lost.is_empty(), "the log ended and the live output began: {lost:?}");
}
