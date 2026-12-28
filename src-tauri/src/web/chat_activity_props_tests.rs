//! Property for what a chat list shows for every chat (#3012, P1.3az), from b2a99ea9e (#1707):
//! a surface that had not opened a chat never saw its turns start or end, so its row stayed
//! idle. The host now keeps one record per chat and sends every change to every surface.
//!
//! Two chats go through turns, work outside turns, prompts, reads, closing, agents dying,
//! moves between agents and deletion. Some events arrive after a newer one. Nothing is
//! remembered between steps on the test's side: what each chat should show is searched for in
//! the list of everything that happened to it. A surface that only follows the changes must
//! show the same as one that has just connected.

use proptest::prelude::*;
use proptest::sample::select;

use super::*;

const CHATS: [&str; 2] = ["one", "two"];
const AGENTS: [&str; 3] = ["a", "b", "c"];
const EPOCH: &str = "epoch";

type Agent = &'static str;

/// What can happen in a chat's log, and one thing that can happen beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    TurnOpened(Agent),
    TurnEnded,
    Working(Agent, bool),
    /// An agent's copy of the chat is closed.
    Closed(Agent),
    /// A prompt is raised, or withdrawn.
    Prompt(Agent, bool),
    AgentEnded(Agent),
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Event(usize, Kind),
    /// Two events numbered in this order, but seen the other way round.
    Swapped(usize, Kind, Kind),
    AgentEnded(Agent),
    /// The user answers what is pending, which is no event of its own.
    Answered(usize),
    /// A surface has read up to this many events before the log's end.
    Read(usize, u64),
    Deleted(usize),
}

fn event() -> impl Strategy<Value = Kind> {
    let agent = || select(&AGENTS[..]);
    prop_oneof![
        3 => agent().prop_map(Kind::TurnOpened),
        3 => Just(Kind::TurnEnded),
        4 => (agent(), any::<bool>()).prop_map(|(a, on)| Kind::Working(a, on)),
        2 => agent().prop_map(Kind::Closed),
        2 => (agent(), any::<bool>()).prop_map(|(a, raised)| Kind::Prompt(a, raised)),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let chat = || 0..CHATS.len();
    prop_oneof![
        12 => (chat(), event()).prop_map(|(c, e)| Step::Event(c, e)),
        2 => (chat(), event(), event()).prop_map(|(c, e, f)| Step::Swapped(c, e, f)),
        2 => select(&AGENTS[..]).prop_map(Step::AgentEnded),
        2 => chat().prop_map(Step::Answered),
        3 => (chat(), prop_oneof![2 => Just(0), 1 => 0u64..6]).prop_map(|(c, n)| Step::Read(c, n)),
        1 => chat().prop_map(Step::Deleted),
    ]
}

/// Everything that happened to one chat.
#[derive(Default)]
struct Chat {
    /// The number of the last event in its log.
    head: u64,
    /// What counted, in order, with its number. Nothing after the chat is deleted.
    happened: Vec<(u64, Kind)>,
    pending: bool,
    read: Option<u64>,
    deleted: bool,
}

impl Chat {
    /// The agent at work in the chat before its `i`th event: the last to start something.
    fn agent(&self, i: usize) -> Option<Agent> {
        self.happened[..i].iter().rev().find_map(|(_, k)| match k {
            Kind::TurnOpened(agent) | Kind::Working(agent, true) => Some(*agent),
            _ => None,
        })
    }

    /// Whether something that `starts` happened, and nothing that `stops` it since. `stops`
    /// also gets the agent at work at that moment.
    fn lasting(
        &self,
        starts: impl Fn(Kind) -> bool,
        stops: impl Fn(Kind, Option<Agent>) -> bool,
    ) -> bool {
        let Some(started) = self.happened.iter().rposition(|(_, k)| starts(*k)) else {
            return false;
        };
        (started + 1..self.happened.len()).all(|i| !stops(self.happened[i].1, self.agent(i)))
    }

    /// A turn lasts until it ends, or the agent at work closes the chat or dies.
    fn turn_open(&self) -> bool {
        self.lasting(
            |k| matches!(k, Kind::TurnOpened(_)),
            |k, agent| match k {
                Kind::TurnEnded => true,
                Kind::Closed(by) | Kind::AgentEnded(by) => agent == Some(by),
                _ => false,
            },
        )
    }

    /// Work outside a turn lasts until its own agent stops it, closes the chat or dies, or
    /// another agent takes the chat over.
    fn working(&self) -> bool {
        self.lasting(
            |k| matches!(k, Kind::Working(_, true)),
            |k, agent| match k {
                Kind::Working(by, false) | Kind::Closed(by) | Kind::AgentEnded(by) => {
                    agent == Some(by)
                }
                Kind::TurnOpened(by) => agent != Some(by),
                _ => false,
            },
        )
    }

    fn turn_end(&self) -> Option<u64> {
        let ends = self.happened.iter().filter(|(_, k)| *k == Kind::TurnEnded);
        ends.map(|(seq, _)| *seq).max()
    }

    /// Busy, needs you, unread.
    fn shows(&self) -> (bool, bool, bool) {
        if self.deleted {
            return (false, false, false);
        }
        let unread = self
            .turn_end()
            .is_some_and(|end| self.read.is_none_or(|read| read < end));
        (self.turn_open() || self.working(), self.pending, unread)
    }

    fn inputs(&self) -> ActivityInputs {
        ActivityInputs {
            needs_you: self.pending,
            read: self.read.map(|seq| ReadMark {
                log_epoch: EPOCH.to_owned(),
                seq,
            }),
            log_epoch: Some(EPOCH.to_owned()),
            project_id: Some("project".to_owned()),
            never_unread: false,
        }
    }
}

fn activity_event(kind: Kind) -> ActivityEvent {
    let agent_id = |agent: Agent| Some(agent.to_owned());
    match kind {
        Kind::TurnOpened(a) => ActivityEvent::TurnOpened {
            agent_id: agent_id(a),
        },
        Kind::TurnEnded => ActivityEvent::TurnEnded,
        Kind::Working(a, working) => ActivityEvent::Working {
            agent_id: agent_id(a),
            working,
        },
        // As the relay reads it, so that the agent is known to come along.
        Kind::Closed(a) => ActivityEvent::parse("session_closed", &json!({ "agentId": a }))
            .expect("an event chat activity follows"),
        Kind::Prompt(a, _) => ActivityEvent::Prompt {
            agent_id: agent_id(a),
        },
        Kind::AgentEnded(_) => unreachable!("not an event of the log"),
    }
}

/// The host, and what a surface that only follows the changes shows.
#[derive(Default)]
struct Host {
    activities: ChatActivities,
    followed: BTreeMap<String, ChatActivity>,
}

impl Host {
    fn changed(&mut self, chat: usize, record: Option<ChatActivity>) {
        let Some(record) = record else { return };
        let before = if record.is_idle() {
            self.followed.remove(CHATS[chat])
        } else {
            self.followed.insert(CHATS[chat].to_owned(), record.clone())
        };
        // An idle chat may be announced as idle again: it is forgotten in between.
        assert_ne!(before, Some(record), "announced without a change");
    }

    /// The event numbered `seq` is seen. It counts unless a newer one was, or the chat is gone.
    fn see(&mut self, chats: &mut [Chat; 2], c: usize, seq: u64, kind: Kind, late: bool) {
        if !late && !chats[c].deleted {
            chats[c].happened.push((seq, kind));
        }
        let inputs = || chats[c].inputs();
        let record = self
            .activities
            .observe(CHATS[c], seq, activity_event(kind), inputs);
        self.changed(c, record);
    }

    fn refresh(&mut self, chats: &[Chat; 2], c: usize) {
        let record = self.activities.refresh(CHATS[c], || chats[c].inputs());
        self.changed(c, record);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn a_chat_shows_what_happened_to_it(
        steps in proptest::collection::vec(step(), 0..40),
    ) {
        let mut host = Host::default();
        let mut chats = [Chat::default(), Chat::default()];
        for step in &steps {
            match *step {
                Step::Event(c, kind) => {
                    chats[c].head += 1;
                    if let Kind::Prompt(_, raised) = kind {
                        chats[c].pending = raised;
                    }
                    let seq = chats[c].head;
                    host.see(&mut chats, c, seq, kind, false);
                }
                Step::Swapped(c, first, second) => {
                    chats[c].head += 2;
                    for kind in [first, second] {
                        if let Kind::Prompt(_, raised) = kind {
                            chats[c].pending = raised;
                        }
                    }
                    let seq = chats[c].head;
                    host.see(&mut chats, c, seq, second, false);
                    host.see(&mut chats, c, seq - 1, first, true);
                }
                Step::AgentEnded(agent) => {
                    for chat in &mut chats {
                        let seq = chat.head;
                        chat.happened.push((seq, Kind::AgentEnded(agent)));
                    }
                    for id in host.activities.agent_ended(agent) {
                        let c = CHATS.iter().position(|chat| *chat == id).expect("a chat");
                        host.refresh(&chats, c);
                    }
                }
                Step::Answered(c) => {
                    chats[c].pending = false;
                    for id in host.activities.needing_you() {
                        let c = CHATS.iter().position(|chat| *chat == id).expect("a chat");
                        host.refresh(&chats, c);
                    }
                }
                Step::Read(c, before_end) => {
                    let chat = &mut chats[c];
                    chat.read = chat.read.max(Some(chat.head.saturating_sub(before_end)));
                    host.refresh(&chats, c);
                }
                Step::Deleted(c) => {
                    let shown = chats[c].shows() != (false, false, false);
                    chats[c].deleted = true;
                    prop_assert_eq!(host.activities.forget(CHATS[c]), shown);
                    host.followed.remove(CHATS[c]);
                }
            }
            let connected = host.activities.snapshot();
            for (chat, id) in chats.iter().zip(CHATS) {
                let record = host.activities.get(id);
                let shows = (record.busy, record.needs_you, record.unread);
                prop_assert_eq!(shows, chat.shows(), "{} after {:?} in {:?}", id, step, steps);
                prop_assert_eq!(connected.get(id), (!record.is_idle()).then_some(&record));
                for agent in AGENTS {
                    let another = chat.shows().0 && chat.agent(chat.happened.len()) != Some(agent);
                    prop_assert_eq!(host.activities.works_for_another(id, agent), another);
                }
                if record.unread {
                    let end = record.turn_end.map(|end| (end.log_epoch, end.seq));
                    prop_assert_eq!(end, chat.turn_end().map(|seq| (EPOCH.to_owned(), seq)));
                }
            }
            prop_assert_eq!(&host.followed, &connected, "after {:?} in {:?}", step, steps);
        }
    }
}
