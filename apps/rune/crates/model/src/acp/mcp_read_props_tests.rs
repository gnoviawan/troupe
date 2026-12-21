//! Model-based property for the MCP registry read (#3012, P1.3h), from 1ed2b1861 (#2803): a
//! read asked for while one is in flight used to be dropped, so the registry could stay on the
//! list read before the change that asked for it. It now runs once the read in flight answers,
//! as React's `await loadMcpServers()` does.
//!
//! A random sequence of asks and answers (a list or a failure) runs through the store, and the
//! reads it starts are checked against the rule after every step.

use proptest::prelude::*;
use serde_json::json;

use super::mcp::McpError;
use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: false,
    };
    step(state, event, &mut env)
}

fn reads(effects: &[Effect]) -> Vec<Effect> {
    effects
        .iter()
        .filter(|e| matches!(e, Effect::LoadMcpServers { reload: false }))
        .cloned()
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// Something asks for the registry (`loadMcpServers`).
    Ask,
    /// The read in flight answers with a list.
    Answer,
    /// The read in flight fails.
    Fail,
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![3 => Just(Step::Ask), 2 => Just(Step::Answer), 1 => Just(Step::Fail)]
}

proptest! {
    /// At most one read is in flight; an ask with none in flight starts one at once; asks made
    /// while one is in flight become one read started when it answers (whether it read a list
    /// or failed); no read starts without an ask; and once every read has answered, the last
    /// ask has been served by a read that started after it.
    #[test]
    fn every_ask_is_served_by_one_read_at_a_time(steps in proptest::collection::vec(step_strategy(), 1..30)) {
        let mut state = State::default();
        // The read in flight, if any, and whether an ask came while it was.
        let mut in_flight: Option<Effect> = None;
        let mut asked_during = false;
        // Whether the last ask has been served by a read started at or after it.
        let mut unserved = false;
        let mut drain = steps.clone();
        drain.extend(std::iter::repeat_n(Step::Answer, 3));
        for (n, step) in drain.iter().enumerate() {
            let started = match step {
                Step::Ask => {
                    let started = reads(&apply(&mut state, serde_json::from_value(json!({ "loadMcpServers": [] })).expect("an event")));
                    unserved = true;
                    if in_flight.is_some() {
                        prop_assert!(started.is_empty(), "a second read while one is in flight, step {} of {:?}", n, steps);
                        asked_during = true;
                    } else {
                        prop_assert_eq!(started.len(), 1, "an ask with none in flight reads at once, step {} of {:?}", n, steps);
                    }
                    started
                }
                Step::Answer | Step::Fail => {
                    let Some(read) = in_flight.take() else { continue };
                    let event = match step {
                        Step::Answer => Event::McpCommandDone(read, json!([])),
                        _ => Event::McpCommandFailed(read, McpError { message: "disk gone".into(), code: None }),
                    };
                    let started = reads(&apply(&mut state, event));
                    let expected = usize::from(std::mem::take(&mut asked_during));
                    prop_assert_eq!(started.len(), expected, "asks during the read become one read after it, step {} of {:?}", n, steps);
                    started
                }
            };
            if let Some(read) = started.into_iter().next() {
                in_flight = Some(read);
                unserved = false;
            }
            prop_assert_eq!(state.mcp_read_pending, in_flight.is_some(), "step {} of {:?}", n, steps);
        }
        prop_assert!(in_flight.is_none() && !unserved, "an ask left unserved after {:?}", steps);
    }
}
