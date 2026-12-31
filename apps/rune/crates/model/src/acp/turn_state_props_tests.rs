//! Whether a chat is busy, through everything that can happen to its agent. The rules: a chat with an
//! open turn is busy, a chat whose agent is gone is not, and a chat is busy exactly while a turn runs
//! or a prompt is on its way. If they broke, a chat would show Stop for ever and put every new message
//! into a queue that never moves, or look idle in the middle of an answer and start a second turn.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use serde_json::json;

use super::Event;
use super::queue_props_tests::{Step, World, step as queue_step};

#[derive(Clone, Debug)]
enum Life {
    /// What `queue_props_tests` plays: sending, steering, answers and ends of turns.
    Queue(Step),
    /// The reply to the oldest prompt is lost. The host has it or not, and may say itself that it can't tell.
    ReplyLost { taken: bool, unknown: bool },
    /// The timer of a prompt nobody confirmed runs out: it goes out again.
    Resend,
    /// The user asks whether it went through.
    Recheck,
    Stop,
    /// The turn that runs fails. Its end can follow.
    TurnFails { end_follows: bool },
    /// The chat was read again from the host's log, while another device's turn may run.
    ReadAgain,
    AgentWorks(bool),
    AgentCrashes { named: bool },
    /// It is stopped or let go.
    AgentLeaves,
    ChatCloses,
}

fn life() -> impl Strategy<Value = Life> {
    prop_oneof![
        24 => queue_step().prop_map(Life::Queue),
        4 => (any::<bool>(), prop::bool::weighted(0.3)).prop_map(|(taken, unknown)| Life::ReplyLost { taken, unknown }),
        3 => Just(Life::Resend),
        1 => Just(Life::Recheck),
        3 => Just(Life::Stop),
        2 => any::<bool>().prop_map(|end_follows| Life::TurnFails { end_follows }),
        2 => Just(Life::ReadAgain),
        2 => any::<bool>().prop_map(Life::AgentWorks),
        1 => any::<bool>().prop_map(|named| Life::AgentCrashes { named }),
        1 => Just(Life::AgentLeaves),
        1 => Just(Life::ChatCloses),
    ]
}

struct Chat {
    world: World,
    /// Prompts the user stopped before the host confirmed them.
    abandoned: BTreeSet<String>,
    /// Neither the agent nor the chat is gone.
    alive: bool,
}

impl Chat {
    fn new(steers: bool) -> Chat {
        let mut world = World::new(steers);
        world.lives_on = false;
        Chat { world, abandoned: BTreeSet::new(), alive: true }
    }

    fn step(&mut self, step: &Life) -> Result<(), TestCaseError> {
        let failure = |named: bool| match named {
            true => json!({ "agentId": "agent-1", "sessionId": "s1", "message": "it broke" }),
            false => json!({ "agentId": "agent-1", "message": "it broke" }),
        };
        let gone = matches!(step, Life::AgentCrashes { .. } | Life::AgentLeaves | Life::ChatCloses);
        if gone && !self.alive {
            // It ends once.
            return Ok(());
        }
        let known = self.world.prompts.front().is_some_and(|(turn, _)| self.world.started.contains(turn));
        match step {
            Life::Queue(Step::Answer { late, .. }) if known => {
                // It was sent again, and the host has it already.
                let (turn, _) = self.world.prompts.pop_front().expect("a prompt");
                if *late {
                    self.world.finish();
                    self.world.close();
                }
                self.world.settle("promptSettled", ("turnId", &turn), json!({ "answered": { "receipt": "accepted" } }));
            }
            // Nobody answers for an agent that is gone, and no other device can use it.
            Life::Queue(Step::Answer { .. } | Step::Steer(..) | Step::OtherDevice | Step::Handover | Step::Finish) | Life::ReplyLost { .. } if !self.alive => {}
            Life::Queue(step) => self.world.step(step)?,
            Life::ReplyLost { taken, unknown } => {
                if let Some((turn, blocks)) = self.world.prompts.pop_front() {
                    if *taken && !known && self.world.running.is_none() {
                        self.world.start(&turn, &blocks);
                    }
                    self.world.settle("promptSettled", ("turnId", &turn), json!({ "uncertain": { "message": "lost", "outcomeUnknown": unknown } }));
                }
            }
            Life::Resend => {
                for generation in std::mem::take(&mut self.world.resends) {
                    self.world.apply(Event::PromptResendDue("s1".into(), generation));
                }
            }
            Life::Recheck => self.world.event(json!({ "recheckPromptCommand": "s1" })),
            Life::Stop => {
                let waits = self.world.state.prompt_command_states.get("s1").and_then(|state| state["commandId"].as_str().map(str::to_owned));
                self.abandoned.extend(waits);
                self.world.apply(Event::CancelPrompt("s1".into()));
            }
            Life::TurnFails { end_follows } => {
                if let Some(turn) = self.world.running.take() {
                    self.world.event(json!({ "_onAgentError": failure(true) }));
                    if *end_follows {
                        self.world.event(json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "s1", "turnId": turn, "stopReason": "error" }, null] }));
                    }
                }
            }
            Life::ReadAgain => {
                // As `install_snapshot_events` of the app ends, once the log is on screen.
                let state = &mut self.world.state;
                let unheard = state.unheard_prompts("s1", |turn| self.world.started.contains(turn));
                state.set_other_turn("s1", self.world.running.as_deref());
                if self.world.running.as_deref().is_some_and(|turn| turn.starts_with("theirs-")) && !unheard.waiting() {
                    state.follow_other_turn("s1");
                }
                state.keep_unheard_turn("s1", unheard);
                if state.prompt_command_states.contains_key("s1") {
                    self.world.apply(Event::ResendPendingPrompts(Some("s1".into())));
                }
            }
            // Only outside a turn.
            Life::AgentWorks(works) if self.alive && self.world.running.is_none() => self.world.work(*works),
            Life::AgentWorks(_) => {}
            Life::AgentCrashes { named } => {
                self.world.event(json!({ "_onAgentCrashed": failure(*named) }));
                self.world.event(json!({ "_onAgentDisconnected": { "agentId": "agent-1", "reason": "crashed" } }));
            }
            Life::AgentLeaves => self.world.event(json!({ "_onAgentDisconnected": { "agentId": "agent-1", "reason": "killed" } })),
            Life::ChatCloses => self.world.event(json!({ "_onSessionClosed": { "agentId": "agent-1", "sessionId": "s1" } })),
        }
        self.world.close();
        if std::mem::take(&mut self.world.cancels) > 0 {
            // The host stops the turn that runs.
            self.world.finish();
            self.world.close();
        }
        if gone {
            self.alive = false;
            self.world.running = None;
        }
        if !self.alive {
            self.world.steers.clear();
            while let Some((turn, _)) = self.world.prompts.pop_front() {
                self.world.settle("promptSettled", ("turnId", &turn), json!({ "failed": { "message": "gone", "agent_dead": true } }));
            }
            self.world.close();
        }
        self.check(gone)
    }

    fn check(&self, gone: bool) -> Result<(), TestCaseError> {
        for session in self.world.state.sessions.values() {
            let open = session.open_turn_id.as_deref().is_some_and(|id| !id.is_empty());
            prop_assert!(!open || session.active_turn, "the turn {:?} is open, and the chat looks idle", session.open_turn_id);
            prop_assert!(!gone || (!open && !session.active_turn), "the agent is gone, and the chat still has the turn {:?}", session.open_turn_id);
        }
        if !self.alive {
            return Ok(());
        }
        let session = &self.world.state.sessions["s1"];
        let waits = self.world.state.prompt_command_states.contains_key("s1");
        let sent = self.world.prompts.iter().any(|(turn, _)| !self.world.started.contains(turn) && !self.abandoned.contains(turn));
        let busy = self.world.running.is_some() || sent || waits;
        prop_assert_eq!(session.active_turn, busy, "a turn runs: {:?}, a prompt is on its way: {}, one waits to be confirmed: {}", self.world.running, sent, waits);
        prop_assert_eq!(session.turn_busy(), busy || self.world.works, "the agent works on its own: {}", self.world.works);
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    #[test]
    fn a_chat_is_busy_exactly_while_something_runs(steers in any::<bool>(), steps in prop::collection::vec(life(), 1..40)) {
        let mut chat = Chat::new(steers);
        for step in &steps {
            chat.step(step)?;
        }
    }
}

fn played(steps: &[Life]) -> Chat {
    let mut chat = Chat::new(false);
    for step in steps {
        chat.step(step).expect("the rules hold");
    }
    chat
}

/// Two devices send at the same time. The other one is first, and its turn fails at once: this
/// one's prompt is still on its way, and the chat must not look idle while it runs.
#[test]
fn a_turn_of_another_device_that_fails_leaves_this_ones_prompt_open() {
    let mut chat = played(&[Life::Queue(Step::Send), Life::Queue(Step::OtherDevice), Life::TurnFails { end_follows: true }]);
    assert!(chat.world.state.sessions["s1"].active_turn);
    chat.step(&Life::Queue(Step::Answer { refuse: false, late: false })).expect("it runs now");
    assert!(chat.world.state.sessions["s1"].active_turn);
    chat.step(&Life::Queue(Step::Finish)).expect("and ends");
    assert!(!chat.world.state.sessions["s1"].turn_busy());
}
