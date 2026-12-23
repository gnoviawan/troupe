//! Model-based property test for the terminal state snapshot a client reads when it attaches
//! (#3012, P1.3ag), from 1293b19f3 (#704): a client that attached before the first
//! cwd-tracking event saw `null`, so `seed_cwd` now fills the spawn-time cwd, but only while
//! the snapshot has none, so a tracked cwd always wins, in either order.
//!
//! Random sequences over two terminals seed a cwd, emit every event kind (cwd, branch, git
//! status, exit code, exit, and lifecycle events that carry their own cwd), and remove a
//! terminal. After every step each terminal's snapshot must match a model of the rules:
//! - a seed fills only an absent cwd;
//! - each event kind sets its own field, and a lifecycle event leaves the snapshot alone;
//! - an exit marks the terminal exited with its code;
//! - remove clears the terminal.
//!
//! A subscriber must also receive every emitted event, in order, and nothing for a seed or a
//! remove.

use std::collections::HashMap;

use proptest::prelude::*;
use tokio::sync::broadcast::error::TryRecvError;

use super::{TerminalEvent, TerminalEventHub};
use crate::trackers::git_tracker::GitStatus;

const TERMINALS: [&str; 2] = ["t1", "t2"];
const CWDS: [&str; 3] = ["/home/me", "/srv/app", "/tmp/x"];
const BRANCHES: [&str; 2] = ["main", "topic"];

#[derive(Clone, Debug)]
enum Op {
    Seed(usize, usize),
    Cwd(usize, usize),
    Branch(usize, Option<usize>),
    Status(usize, Option<u32>),
    ExitCode(usize, i32),
    Exit(usize, Option<i32>),
    Lifecycle(usize, Option<usize>),
    Remove(usize),
}

fn op() -> impl Strategy<Value = Op> {
    let t = 0..TERMINALS.len();
    let cwd = 0..CWDS.len();
    prop_oneof![
        3 => (t.clone(), cwd.clone()).prop_map(|(t, c)| Op::Seed(t, c)),
        3 => (t.clone(), cwd.clone()).prop_map(|(t, c)| Op::Cwd(t, c)),
        2 => (t.clone(), proptest::option::of(0..BRANCHES.len()))
            .prop_map(|(t, b)| Op::Branch(t, b)),
        2 => (t.clone(), proptest::option::of(0u32..3)).prop_map(|(t, s)| Op::Status(t, s)),
        1 => (t.clone(), -2i32..3).prop_map(|(t, c)| Op::ExitCode(t, c)),
        1 => (t.clone(), proptest::option::of(-2i32..3)).prop_map(|(t, c)| Op::Exit(t, c)),
        2 => (t.clone(), proptest::option::of(cwd)).prop_map(|(t, c)| Op::Lifecycle(t, c)),
        1 => t.prop_map(Op::Remove),
    ]
}

fn status(modified: u32) -> GitStatus {
    GitStatus {
        modified,
        staged: 0,
        untracked: 0,
        ahead: 0,
        behind: 0,
        has_changes: modified > 0,
    }
}

/// The event an op emits, if any.
fn event(op: &Op) -> Option<TerminalEvent> {
    let id = |t: usize| TERMINALS[t].to_owned();
    Some(match op.clone() {
        Op::Seed(..) | Op::Remove(_) => return None,
        Op::Cwd(t, c) => TerminalEvent::CwdChanged {
            terminal_id: id(t),
            cwd: CWDS[c].to_owned(),
        },
        Op::Branch(t, b) => TerminalEvent::GitBranchChanged {
            terminal_id: id(t),
            branch: b.map(|b| BRANCHES[b].to_owned()),
        },
        Op::Status(t, s) => TerminalEvent::GitStatusChanged {
            terminal_id: id(t),
            status: s.map(status),
        },
        Op::ExitCode(t, c) => TerminalEvent::ExitCodeChanged {
            terminal_id: id(t),
            exit_code: c,
        },
        Op::Exit(t, c) => TerminalEvent::Exit {
            lifecycle_sequence: None,
            terminal_id: id(t),
            exit_code: c,
            signal: None,
        },
        Op::Lifecycle(t, c) => TerminalEvent::SessionLifecycle {
            lifecycle_sequence: None,
            terminal_id: id(t),
            session_id: "s".into(),
            kind: "prompt".into(),
            nonce: None,
            prompt_suppressed: false,
            line_empty: false,
            exit_code: None,
            prompt_generation: None,
            cwd: c.map(|c| CWDS[c].to_owned()),
        },
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Snap {
    cwd: Option<String>,
    git_branch: Option<String>,
    git_status: Option<GitStatus>,
    exit_code: Option<i32>,
    exited: bool,
}

fn apply(model: &mut HashMap<usize, Snap>, op: &Op) {
    match op.clone() {
        Op::Seed(t, c) => {
            let snap = model.entry(t).or_default();
            if snap.cwd.is_none() {
                snap.cwd = Some(CWDS[c].to_owned());
            }
        }
        Op::Cwd(t, c) => model.entry(t).or_default().cwd = Some(CWDS[c].to_owned()),
        Op::Branch(t, b) => {
            model.entry(t).or_default().git_branch = b.map(|b| BRANCHES[b].to_owned())
        }
        Op::Status(t, s) => model.entry(t).or_default().git_status = s.map(status),
        Op::ExitCode(t, c) => model.entry(t).or_default().exit_code = Some(c),
        Op::Exit(t, c) => {
            let snap = model.entry(t).or_default();
            snap.exited = true;
            snap.exit_code = c;
        }
        Op::Lifecycle(..) => {}
        Op::Remove(t) => {
            model.remove(&t);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_snapshot_follows_seeds_events_and_removes(
        ops in proptest::collection::vec(op(), 1..40),
    ) {
        let hub = TerminalEventHub::standalone();
        let mut events = hub.subscribe();
        let mut model: HashMap<usize, Snap> = HashMap::new();

        for (step, op) in ops.iter().enumerate() {
            match op {
                Op::Seed(t, c) => hub.seed_cwd(TERMINALS[*t], CWDS[*c]),
                Op::Remove(t) => hub.remove(TERMINALS[*t]),
                _ => hub.emit(event(op).expect("an emitting op")),
            }
            apply(&mut model, op);

            let sent = event(op).map(|e| serde_json::to_value(e).expect("json"));
            let received = match events.try_recv() {
                Ok(e) => Some(serde_json::to_value(e).expect("json")),
                Err(TryRecvError::Empty) => None,
                Err(other) => panic!("step {step}: subscriber {other:?}"),
            };
            prop_assert_eq!(received, sent, "step {} {:?}: the subscriber", step, op);
            // Nothing more: an op emits at most one event, so a duplicate fails here, at the
            // step that sent it, even on the last step.
            prop_assert!(
                matches!(events.try_recv(), Err(TryRecvError::Empty)),
                "step {} {:?}: an extra event",
                step,
                op
            );

            for (t, id) in TERMINALS.iter().enumerate() {
                let s = hub.snapshot(id);
                let got = Snap {
                    cwd: s.cwd,
                    git_branch: s.git_branch,
                    git_status: s.git_status,
                    exit_code: s.exit_code,
                    exited: s.exited,
                };
                let want = model.get(&t).cloned().unwrap_or_default();
                prop_assert_eq!(got, want, "step {} {:?}: terminal {}", step, op, id);
            }
        }
    }
}
