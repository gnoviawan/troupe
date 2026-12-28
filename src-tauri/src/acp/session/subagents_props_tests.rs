//! Model-based property for the open tool calls each sub-agent session left, from 887bed08f
//! (#2205, #2249) (#3012, P1.4h).
//!
//! A sub-agent that settles closes the tool calls it left open, and a dead agent's teardown
//! closes every child's. Both read these lists, so a call missing from them stays running in
//! the chat, and a call listed twice gets two ends.

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::sample::select;

use super::subagents::SubagentRoutes;

const CHATS: [&str; 2] = ["chat-1", "chat-2"];
const CHILDREN: [&str; 4] = ["c0", "c1", "c2", "c3"];
const CALLS: [&str; 3] = ["k0", "k1", "k2"];

#[derive(Clone, Debug)]
enum Op {
    /// A chat or another child spawns a child.
    Register {
        parent: &'static str,
        child: &'static str,
    },
    /// A child sends a tool event: `created` for a `tool_call`, else an update.
    Tool {
        child: &'static str,
        call: &'static str,
        status: Option<&'static str>,
        created: bool,
    },
    Ended(&'static str),
    Running(&'static str),
    /// The chat closed or reloaded.
    Forget(&'static str),
    /// A settle takes the child's open calls.
    Take(&'static str),
}

fn op() -> impl Strategy<Value = Op> {
    let parent = select(&["chat-1", "chat-2", "c0", "c1", "c2", "c3"][..]);
    let child = || select(&CHILDREN[..]);
    prop_oneof![
        2 => (parent, child()).prop_map(|(parent, child)| Op::Register { parent, child }),
        5 => (
            child(),
            select(&CALLS[..]),
            proptest::option::of(select(&["pending", "in_progress", "completed", "failed"][..])),
            any::<bool>(),
        )
            .prop_map(|(child, call, status, created)| Op::Tool { child, call, status, created }),
        1 => child().prop_map(Op::Ended),
        1 => child().prop_map(Op::Running),
        1 => select(&CHATS[..]).prop_map(Op::Forget),
        1 => child().prop_map(Op::Take),
    ]
}

/// The plain model: each known child's root chat, the registration order, and its open
/// calls in the order they opened.
#[derive(Default)]
struct Model {
    root: BTreeMap<&'static str, &'static str>,
    order: Vec<&'static str>,
    open: BTreeMap<&'static str, Vec<&'static str>>,
}

impl Model {
    fn apply(&mut self, op: &Op) -> Option<Vec<&'static str>> {
        match *op {
            Op::Register { parent, child } => {
                if parent != child && !self.root.contains_key(child) {
                    let root = self.root.get(parent).copied().unwrap_or(parent);
                    self.root.insert(child, root);
                    self.order.push(child);
                }
            }
            Op::Tool {
                child,
                call,
                status,
                created,
            } => {
                if self.root.contains_key(child) {
                    let open = match status {
                        Some("completed" | "failed") => Some(false),
                        Some(_) => Some(true),
                        None => created.then_some(true),
                    };
                    let calls = self.open.entry(child).or_default();
                    match open {
                        Some(true) if !calls.contains(&call) => calls.push(call),
                        Some(false) => calls.retain(|c| *c != call),
                        _ => {}
                    }
                    if calls.is_empty() {
                        self.open.remove(child);
                    }
                }
            }
            Op::Ended(_) | Op::Running(_) => {}
            Op::Forget(chat) => {
                self.root.retain(|_, root| *root != chat);
                let root = &self.root;
                self.order.retain(|c| root.contains_key(c));
                self.open.retain(|c, _| root.contains_key(c));
            }
            Op::Take(child) => return Some(self.open.remove(child).unwrap_or_default()),
        }
        None
    }
}

proptest! {
    /// From 887bed08f (#2205): over any run of spawns, tool events, ends, resumes, closed
    /// chats and settles, each child's open calls are exactly the calls whose last event
    /// left them open (a `tool_call` with no status, or a non-terminal status), each listed
    /// once, in the order they opened. An end or a resume keeps them for the settle; a
    /// closed chat drops its children's; a settle takes them once. The children with open
    /// calls come in spawn order, each with its route to its own chat.
    #[test]
    fn open_calls_follow_the_last_event_of_each_call(ops in proptest::collection::vec(op(), 0..40)) {
        let mut routes = SubagentRoutes::default();
        let mut model = Model::default();
        for op in &ops {
            let taken = match *op {
                Op::Register { parent, child } => {
                    routes.register(parent, child);
                    None
                }
                Op::Tool { child, call, status, created } => {
                    routes.note_tool_event(child, call, status, created);
                    None
                }
                Op::Ended(child) => {
                    routes.mark_ended(child);
                    None
                }
                Op::Running(child) => {
                    routes.mark_running(child);
                    None
                }
                Op::Forget(chat) => {
                    drop(routes.forget_root(chat));
                    None
                }
                Op::Take(child) => Some(routes.take_open_calls(child)),
            };
            let want = model.apply(op);
            if let (Some(got), Some(want)) = (taken, want) {
                prop_assert_eq!(got, want, "after {:?}", op);
            }
            let got: Vec<(String, String)> = routes
                .with_open_calls()
                .into_iter()
                .map(|(child, route)| (child, route.root_session_id))
                .collect();
            let want: Vec<(String, String)> = model
                .order
                .iter()
                .filter(|c| model.open.contains_key(*c))
                .map(|c| ((*c).to_owned(), model.root[c].to_owned()))
                .collect();
            prop_assert_eq!(got, want, "after {:?}", op);
        }
        // Every open call is still listed for its settle.
        for child in CHILDREN {
            let want: Vec<String> = model.open.get(child).map(|calls| calls.iter().map(|c| (*c).to_owned()).collect()).unwrap_or_default();
            prop_assert_eq!(routes.take_open_calls(child), want);
        }
    }
}
