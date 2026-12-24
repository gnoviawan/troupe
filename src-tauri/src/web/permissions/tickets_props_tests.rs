//! Property for the approvals a chat is waiting on (#3012, P1.3ba), from 5304212cf (#1599): a
//! client that reconnected never got a pending approval back, so its card was gone while the
//! agent kept waiting. A request that arrived after its turn had ended could also stay pending
//! for good.
//!
//! Three chats, in which three agents ask for approvals, some of them for a turn that is already
//! over. Requests are answered, answered elsewhere, or dropped as turns, chats and agents end.
//! The test keeps one flat list of every request ever made and marks those that are over:
//! - what a reconnecting client gets is every request of the chat that isn't, in order;
//! - only the first of them can be answered, and only with one of its own options;
//! - a request that is over says so, and who answered it, and never comes back.

use proptest::prelude::*;
use proptest::sample::{select, Index};
use serde_json::json;

use super::*;

const CHATS: [&str; 3] = ["one", "two", "three"];
const AGENTS: [&str; 3] = ["a", "b", "c"];

/// How a request is answered. Every request has options of its own.
#[derive(Clone, Copy, Debug)]
enum Reply {
    Own(&'static str),
    Dismissed,
    /// An option of some other request, often one that waits too.
    OfAnother(Index),
    Unknown,
}

#[derive(Clone, Debug)]
enum Step {
    /// An agent asks in a chat, for one of its last turns or for none.
    Ask(usize, usize, Option<usize>),
    /// One of the requests that wait, or any request ever made, gets an answer.
    Answer(bool, Index, Reply, bool),
    /// It was answered elsewhere.
    Settled(bool, Index),
    /// The chat's current turn ends. The agent whose turn it was may not be known.
    TurnEnded(usize, Option<usize>),
    /// An older turn is reported as ended once more.
    TurnEndedAgain(usize, usize),
    TurnCancelled(usize, usize),
    ChatClosed(usize),
    ChatForgotten(usize),
    AgentGone(usize),
}

fn step() -> impl Strategy<Value = Step> {
    let chat = || 0..CHATS.len();
    let agent = || 0..AGENTS.len();
    let reply = prop_oneof![
        3 => select(&["allow", "deny"][..]).prop_map(Reply::Own),
        1 => Just(Reply::Dismissed),
        2 => any::<Index>().prop_map(Reply::OfAnother),
        1 => Just(Reply::Unknown),
    ];
    prop_oneof![
        10 => (chat(), agent(), prop::option::weighted(0.8, 0usize..7))
            .prop_map(|(c, a, back)| Step::Ask(c, a, back)),
        6 => (prop::bool::weighted(0.7), any::<Index>(), reply, any::<bool>())
            .prop_map(|(open, i, reply, named)| Step::Answer(open, i, reply, named)),
        1 => (prop::bool::weighted(0.8), any::<Index>())
            .prop_map(|(open, i)| Step::Settled(open, i)),
        4 => (chat(), prop::option::weighted(0.8, agent()))
            .prop_map(|(c, a)| Step::TurnEnded(c, a)),
        1 => (chat(), 0usize..7).prop_map(|(c, back)| Step::TurnEndedAgain(c, back)),
        1 => (chat(), agent()).prop_map(|(c, a)| Step::TurnCancelled(c, a)),
        1 => chat().prop_map(Step::ChatClosed),
        1 => chat().prop_map(Step::ChatForgotten),
        1 => agent().prop_map(Step::AgentGone),
    ]
}

struct Request {
    id: String,
    chat: usize,
    agent: usize,
    payload: Value,
    over: bool,
    answered_by: Option<String>,
}

/// Every request ever made, and every turn end a chat has seen since it was last forgotten.
#[derive(Default)]
struct Story {
    requests: Vec<Request>,
    /// The number of each chat's current turn.
    turn: [usize; 3],
    ended: [Vec<usize>; 3],
}

impl Story {
    fn waiting(&self, chat: usize) -> Vec<&Request> {
        let of_chat = |r: &&Request| r.chat == chat && !r.over;
        self.requests.iter().filter(of_chat).collect()
    }

    /// Whether the chat still remembers that `turn` ended: it was among the last four to end.
    fn turn_is_over(&self, chat: usize, turn: usize) -> bool {
        self.ended[chat].iter().rev().take(4).any(|t| *t == turn)
    }

    fn end(&mut self, which: impl Fn(&Request) -> bool) -> usize {
        let ending = self.requests.iter_mut().filter(|r| !r.over && which(r));
        ending.map(|r| r.over = true).count()
    }

    /// One of the requests that wait, or of all of them.
    fn pick(&self, open: bool, at: &Index) -> Option<usize> {
        let picked = |r: &Request| !open || !r.over;
        let all: Vec<usize> = (0..self.requests.len())
            .filter(|i| picked(&self.requests[*i]))
            .collect();
        (!all.is_empty()).then(|| *at.get(&all))
    }
}

fn agent_id(agent: usize) -> AgentId {
    AgentId(AGENTS[agent].to_owned())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn a_chat_waits_on_every_request_that_is_not_over(
        steps in proptest::collection::vec(step(), 0..50),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        // Its manager knows no agents, so an answer is taken and the agent call is only logged.
        let host = PermissionRendezvous::default();
        let mut story = Story::default();
        for (n, step) in steps.iter().enumerate() {
            match step.clone() {
                Step::Ask(chat, agent, back) => {
                    let id = format!("perm-{n}");
                    let turn = back.map(|back| story.turn[chat].saturating_sub(back));
                    let mut payload = json!({
                        "agentId": AGENTS[agent], "sessionId": CHATS[chat], "requestId": id,
                        "toolCall": { "toolCallId": n },
                        "options": [
                            { "optionId": format!("allow {id}") },
                            { "optionId": format!("deny {id}") },
                        ],
                    });
                    if let Some(turn) = turn {
                        payload["turnId"] = json!(format!("turn-{turn}"));
                    }
                    host.register_event(&payload);
                    let over = turn.is_some_and(|turn| story.turn_is_over(chat, turn));
                    let answered_by = None;
                    story.requests.push(Request { id, chat, agent, payload, over, answered_by });
                }
                Step::Answer(open, at, reply, named) => {
                    let Some(i) = story.pick(open, &at) else { continue };
                    let Request { id, chat, agent, over, .. } = &story.requests[i];
                    let first = story.waiting(*chat).first().is_some_and(|r| r.id == *id);
                    let by = named.then(|| format!("client {n}"));
                    let option = match reply {
                        Reply::Own(option) => Some(format!("{option} {id}")),
                        Reply::Dismissed => None,
                        Reply::OfAnother(at) => {
                            let other = story.pick(true, &at).unwrap_or(i);
                            Some(format!("allow {}", story.requests[other].id))
                        }
                        Reply::Unknown => Some("other".to_owned()),
                    };
                    let has = |option: &String| option.ends_with(&format!(" {id}"));
                    let expected = if *over {
                        Err(RespondError::AlreadyResolved)
                    } else if !first {
                        Err(RespondError::NotFound)
                    } else if !option.as_ref().is_none_or(has) {
                        Err(RespondError::InvalidOption)
                    } else {
                        Ok((agent_id(*agent), CHATS[*chat].to_owned()))
                    };
                    let answer = host.try_respond_as(ClientId::new(), id, option.as_deref(), by.clone());
                    let answer = runtime.block_on(answer);
                    prop_assert_eq!(&answer, &expected, "step {} of {:?}", n, steps);
                    if answer.is_ok() {
                        story.requests[i].over = true;
                        story.requests[i].answered_by = by;
                    }
                }
                Step::Settled(open, at) => {
                    let Some(i) = story.pick(open, &at) else { continue };
                    host.settle(&story.requests[i].id);
                    story.requests[i].over = true;
                }
                Step::TurnEnded(chat, agent) => {
                    let turn = story.turn[chat];
                    let by = agent.map(agent_id);
                    let ended = format!("turn-{turn}");
                    let count = host.release_turn(CHATS[chat], &ended, by.as_ref());
                    let theirs = |r: &Request| agent.is_none_or(|agent| agent == r.agent);
                    prop_assert_eq!(count, story.end(|r| r.chat == chat && theirs(r)));
                    story.ended[chat].push(turn);
                    story.turn[chat] += 1;
                }
                Step::TurnEndedAgain(chat, back) => {
                    let Some(turn) = story.turn[chat].checked_sub(back + 1) else { continue };
                    // Nobody's: it only has to be remembered, and not twice.
                    let nobody = AgentId("nobody".to_owned());
                    host.release_turn(CHATS[chat], &format!("turn-{turn}"), Some(&nobody));
                    if !story.turn_is_over(chat, turn) {
                        story.ended[chat].push(turn);
                    }
                }
                Step::TurnCancelled(chat, agent) => {
                    let count = host.release_agent_session(CHATS[chat], &agent_id(agent));
                    prop_assert_eq!(count, story.end(|r| r.chat == chat && r.agent == agent));
                }
                Step::ChatClosed(chat) => {
                    let count = host.release_session(CHATS[chat]);
                    prop_assert_eq!(count, story.end(|r| r.chat == chat));
                }
                Step::ChatForgotten(chat) => {
                    host.forget_session(CHATS[chat]);
                    story.ended[chat].clear();
                }
                Step::AgentGone(agent) => {
                    let count = host.release_agent(&agent_id(agent));
                    prop_assert_eq!(count, story.end(|r| r.agent == agent));
                }
            }
            for (chat, name) in CHATS.iter().enumerate() {
                let waiting = story.waiting(chat);
                let expected: Vec<Value> = waiting.iter().map(|r| r.payload.clone()).collect();
                prop_assert_eq!(host.pending_requests(name), expected, "{} after {:?}", name, step);
                for (place, request) in waiting.iter().enumerate() {
                    let first = place == 0;
                    let chat = host.session_for_request(&request.id);
                    prop_assert_eq!(chat, first.then(|| (*name).to_owned()));
                    let agent = host.agent_for_request(&request.id);
                    prop_assert_eq!(agent, first.then(|| agent_id(request.agent)));
                    prop_assert_eq!(host.is_queued(&request.id), !first);
                }
            }
            for request in story.requests.iter().filter(|r| r.over) {
                prop_assert!(!host.is_queued(&request.id));
                prop_assert_eq!(host.session_for_request(&request.id), None);
                prop_assert_eq!(host.resolved_by(&request.id), request.answered_by.clone());
            }
        }
    }
}
