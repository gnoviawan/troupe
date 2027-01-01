//! How many clients look at a terminal. The host counts them, and hands out a new claim for a
//! terminal that no one looks at. The rule: the count is the number of attachments, whatever ends
//! them. Too high, and a terminal would count as watched for ever; too low, and the next client to
//! ask would take the terminal away from one that still looks at it.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::tests::{gate_test_ctx, gate_test_state};
use super::*;
use crate::pty::manager::TerminalOutputChunk;
use crate::pty::session_protocol::gate_test_support::silent_terminal;

const CONNECTIONS: usize = 2;
const TERMINALS: usize = 2;

#[derive(Clone, Copy, Debug)]
enum Step {
    Attach(usize, usize),
    AttachWithAWrongClaim(usize, usize),
    /// The socket is gone before the reply is out.
    AttachOnADeadSocket(usize, usize),
    Detach(usize, usize),
    /// A connection exchanges the claim: the others lose the terminal.
    Rotate(usize, usize),
    /// A connection takes the claim back: everyone loses the terminal, for good.
    Revoke(usize, usize),
    /// A connection ends, and another begins.
    Drop(usize),
    Output(usize),
}

fn step() -> impl Strategy<Value = Step> {
    let pair = (0..CONNECTIONS, 0..TERMINALS);
    prop_oneof![
        6 => pair.clone().prop_map(|(c, t)| Step::Attach(c, t)),
        1 => pair.clone().prop_map(|(c, t)| Step::AttachWithAWrongClaim(c, t)),
        2 => pair.clone().prop_map(|(c, t)| Step::AttachOnADeadSocket(c, t)),
        2 => pair.clone().prop_map(|(c, t)| Step::Detach(c, t)),
        3 => pair.clone().prop_map(|(c, t)| Step::Rotate(c, t)),
        1 => pair.prop_map(|(c, t)| Step::Revoke(c, t)),
        2 => (0..CONNECTIONS).prop_map(Step::Drop),
        4 => (0..TERMINALS).prop_map(Step::Output),
    ]
}

struct Connection {
    ctx: ConnectionContext,
    tx: mpsc::Sender<Message>,
    rx: mpsc::Receiver<Message>,
}

impl Connection {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel(1024);
        Connection { ctx: gate_test_ctx(true), tx, rx }
    }
}

struct Terminal {
    id: String,
    claim: String,
    revoked: bool,
    _keep_alive: std::io::PipeWriter,
}

struct World {
    state: AppState,
    terminals: Vec<Terminal>,
    connections: Vec<Connection>,
    /// Who is attached to what, and whether another connection took the claim away. Such an
    /// attachment ends with the next output.
    attached: BTreeMap<(usize, usize), bool>,
}

/// The forwarders are tasks of this thread: let each run until it waits again.
async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

impl World {
    async fn new() -> Self {
        let state = gate_test_state(None);
        let mut terminals = Vec::new();
        for _ in 0..TERMINALS {
            let (spawned, keep_alive) = silent_terminal(&state.pty).await;
            // One more that is always there: a count that went down twice stops at 0 and would
            // look right without it.
            state.pty.get(&spawned.info.id).unwrap().add_live_attachment();
            terminals.push(Terminal { id: spawned.info.id, claim: spawned.claim, revoked: false, _keep_alive: keep_alive });
        }
        let connections = (0..CONNECTIONS).map(|_| Connection::new()).collect();
        World { state, terminals, connections, attached: BTreeMap::new() }
    }

    fn count(&self, terminal: usize) -> usize {
        self.state.pty.get(&self.terminals[terminal].id).unwrap().live_attachments.load(Ordering::Acquire)
    }

    async fn ask(&mut self, (c, t): (usize, usize), type_: &str, claim: &str, dead: bool) -> Result<Value, &'static str> {
        let request = Request {
            id: "r".into(),
            type_: type_.into(),
            payload: json!({ "terminalId": self.terminals[t].id, "claim": claim, "lastSeq": 0 }),
            command_id: crate::web::command_ledger::terminal::ws_kind(type_)
                .map(|_| crate::web::command_ledger::test_clock::fresh_command_id()),
        };
        let connection = &mut self.connections[c];
        let tx = if dead { mpsc::channel(1).0 } else { connection.tx.clone() };
        handle(request, &self.state, &tx, &mut connection.ctx).await.map_err(|(code, _)| code)
    }

    /// The claim is exchanged or taken back by connection `c`.
    fn cut_off(&mut self, (c, t): (usize, usize)) {
        self.attached.remove(&(c, t));
        for ((_, terminal), cut_off) in &mut self.attached {
            *cut_off |= *terminal == t;
        }
    }

    async fn output(&mut self, t: usize) -> Result<(), TestCaseError> {
        let instance = self.state.pty.get(&self.terminals[t].id).unwrap();
        let seq = instance.next_output_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = instance.broadcast_tx.send(TerminalOutputChunk { seq, data: b"x".to_vec() });
        settle().await;
        for (c, connection) in self.connections.iter_mut().enumerate() {
            let mut got = 0;
            while let Ok(message) = connection.rx.try_recv() {
                let Message::Text(text) = message else { continue };
                let frame: Value = serde_json::from_str(&text).unwrap();
                got += usize::from(frame["type"] == "data" && frame["terminalId"] == self.terminals[t].id.as_str() && frame["seq"] == seq);
            }
            match self.attached.get(&(c, t)) {
                Some(false) => prop_assert_eq!(got, 1, "connection {} is attached to {}", c, t),
                None => prop_assert_eq!(got, 0, "connection {} is not attached to {}", c, t),
                // Judged by `a_connection_that_lost_the_claim_gets_no_more_output`.
                Some(true) => {}
            }
        }
        self.attached.retain(|(_, terminal), cut_off| !(*cut_off && *terminal == t));
        Ok(())
    }

    async fn step(&mut self, step: Step) -> Result<(), TestCaseError> {
        match step {
            Step::Attach(c, t) | Step::AttachOnADeadSocket(c, t) => {
                let claim = self.terminals[t].claim.clone();
                let dead = matches!(step, Step::AttachOnADeadSocket(..));
                let answer = self.ask((c, t), "attach", &claim, dead).await;
                if self.terminals[t].revoked {
                    prop_assert_eq!(answer, Err("UNAUTHORIZED"));
                } else if dead {
                    prop_assert_eq!(answer, Err("NETWORK_ERROR"));
                    self.attached.remove(&(c, t));
                } else {
                    prop_assert!(answer.is_ok(), "{:?}", answer);
                    self.attached.insert((c, t), false);
                }
            }
            Step::AttachWithAWrongClaim(c, t) => {
                prop_assert_eq!(self.ask((c, t), "attach", "wrong", false).await, Err("UNAUTHORIZED"));
            }
            Step::Detach(c, t) => {
                prop_assert!(self.ask((c, t), "detach", "", false).await.is_ok());
                self.attached.remove(&(c, t));
            }
            Step::Rotate(c, t) | Step::Revoke(c, t) => {
                let claim = self.terminals[t].claim.clone();
                let rotates = matches!(step, Step::Rotate(..));
                let answer = self.ask((c, t), if rotates { "rotate_claim" } else { "revoke_claim" }, &claim, false).await;
                if self.terminals[t].revoked {
                    prop_assert_eq!(answer, Err("UNAUTHORIZED"));
                } else {
                    prop_assert!(answer.is_ok(), "{:?}", answer);
                    if rotates {
                        self.terminals[t].claim = answer.unwrap()["claim"].as_str().unwrap().to_owned();
                    } else {
                        self.terminals[t].revoked = true;
                    }
                    self.cut_off((c, t));
                }
            }
            Step::Drop(c) => self.drop_connection(c),
            Step::Output(t) => self.output(t).await?,
        }
        settle().await;
        self.check()
    }

    fn drop_connection(&mut self, c: usize) {
        self.connections[c].ctx.release_all(&self.state);
        self.connections[c] = Connection::new();
        self.attached.retain(|(connection, _), _| *connection != c);
    }

    fn check(&self) -> Result<(), TestCaseError> {
        for t in 0..TERMINALS {
            let attached: BTreeSet<_> = self.attached.keys().filter(|(_, terminal)| *terminal == t).collect();
            prop_assert_eq!(self.count(t), attached.len() + 1, "terminal {}: {:?}, and the one that is always there", t, attached);
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn a_terminal_counts_who_is_attached_to_it(steps in prop::collection::vec(step(), 1..40)) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let mut world = World::new().await;
            for step in steps {
                world.step(step).await?;
            }
            for connection in 0..CONNECTIONS {
                world.drop_connection(connection);
            }
            world.check()?;
            for terminal in &world.terminals {
                let instance = world.state.pty.get(&terminal.id).unwrap();
                instance.remove_live_attachment();
                prop_assert!(!instance.has_live_attachment(), "no one looks at it any more");
            }
            Ok::<_, TestCaseError>(())
        })?;
    }
}
