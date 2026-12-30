//! Unsent drafts and their stored copies, against a store that fails, loses replies and
//! outlives the app (gh-2559).

use std::collections::{BTreeMap, VecDeque};

use client::ws::{Command, Output};
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::TestCaseError;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::field;

use crate::State;
use crate::composer::Host;

/// A chat, and a project's launcher.
const HOSTS: usize = 2;
const CHAT: usize = 0;

fn host(at: usize) -> Host {
    if at == CHAT { Host::Chat("chat-1".into()) } else { Host::Launcher("alpha".into()) }
}

#[derive(Clone, Debug)]
enum Step {
    /// Types one letter that was never typed before.
    Type(usize),
    /// The composer is emptied: the user cleared it, or sent the message.
    Empty(usize),
    /// The user edits a message sent earlier: the chat's composer takes its text.
    EditMessage,
    /// Opens or closes the chat's tab, or shows or hides the launcher.
    Toggle(usize),
    /// The store carries out the oldest call of one composer, or answers with an error.
    Answer { which: Index, outcome: Outcome },
    /// Tenths of a second pass.
    Wait(u8),
    /// The link is replaced (Reconnect on an offline computer) and never answers again; what
    /// was on the wire is carried out first, or lost.
    ReplaceLink { carried_out: bool },
    /// The app starts again; the calls on the wire are carried out first, or lost.
    Restart { carried_out: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Done,
    Refused,
    /// Carried out, but the reply is lost.
    Lost,
}

fn step() -> impl Strategy<Value = Step> {
    let composer = || 0..HOSTS;
    let outcome = prop_oneof![5 => Just(Outcome::Done), 1 => Just(Outcome::Refused), 1 => Just(Outcome::Lost)];
    prop_oneof![
        8 => composer().prop_map(Step::Type),
        3 => composer().prop_map(Step::Empty),
        1 => Just(Step::EditMessage),
        3 => composer().prop_map(Step::Toggle),
        8 => (any::<Index>(), outcome).prop_map(|(which, outcome)| Step::Answer { which, outcome }),
        6 => (0..25u8).prop_map(Step::Wait),
        1 => any::<bool>().prop_map(|carried_out| Step::ReplaceLink { carried_out }),
        1 => any::<bool>().prop_map(|carried_out| Step::Restart { carried_out }),
    ]
}

/// What a letter was typed for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Letter {
    Draft,
    /// Cleared or sent.
    Gone,
    /// Part of an earlier message that is being edited.
    Message,
    /// It may still be in the store: the app closed, or an edited message took its place.
    Stored,
}

#[derive(Clone, Debug)]
struct Call {
    id: u64,
    at: usize,
    kind: WsRequestType,
    value: Option<String>,
    /// A read whose chat was closed since: its reply counts for nothing.
    stale: bool,
}

struct World {
    s: State,
    store: [Option<String>; HOSTS],
    wire: VecDeque<Call>,
    seen: usize,
    open: [bool; HOSTS],
    /// What each composer should hold.
    text: [String; HOSTS],
    /// Edited since its draft was asked for, or no longer waiting for it.
    settled: [bool; HOSTS],
    editing: bool,
    letters: BTreeMap<char, (usize, Letter)>,
}

impl World {
    /// The composers in `stored` have a draft from an earlier start.
    fn new(stored: [bool; HOSTS]) -> World {
        let mut world = World {
            s: Self::app(),
            store: Default::default(),
            wire: VecDeque::new(),
            seen: 0,
            open: [false; HOSTS],
            text: Default::default(),
            settled: [false; HOSTS],
            editing: false,
            letters: BTreeMap::new(),
        };
        for at in (0..HOSTS).filter(|at| stored[*at]) {
            let letter = world.new_letter(at, Letter::Stored);
            world.store[at] = Some(letter.to_string());
        }
        world
    }

    fn app() -> State {
        let mut s = crate::tests::loaded();
        s.session.host = Some(crate::host::Host::quiet());
        s.install_new_chat("chat-1", "agent-1");
        s
    }

    fn memory(&self, at: usize) -> String {
        self.s.draft(&host(at)).map(|draft| field::doc_of(&draft.edit).display_text()).unwrap_or_default()
    }

    fn chat_tab(&self) -> Option<String> {
        let leaves = model::workspace::leaves(self.s.session.workspace.root());
        leaves.into_iter().flat_map(|leaf| leaf.tabs.iter()).find_map(|tab| match tab {
            model::workspace::Tab::AgentChat { id, session_id, .. } if session_id == "chat-1" => Some(id.clone()),
            _ => None,
        })
    }

    fn new_letter(&mut self, at: usize, kind: Letter) -> char {
        let letter = char::from_u32('一' as u32 + self.letters.len() as u32).expect("a letter");
        self.letters.insert(letter, (at, kind));
        letter
    }

    fn type_letter(&mut self, at: usize) {
        let kind = if at == CHAT && self.editing { Letter::Message } else { Letter::Draft };
        let letter = self.new_letter(at, kind);
        self.s.draft_mut(&host(at)).edit.insert(&letter.to_string());
        self.s.composer_changed(&host(at));
        self.text[at].push(letter);
        self.settled[at] = true;
    }

    fn mark(&mut self, at: usize, from: Letter, to: Letter) {
        for (of, letter) in self.letters.values_mut() {
            if *of == at && *letter == from {
                *letter = to;
            }
        }
    }

    /// The store answers `call`, and carries it out unless it refuses.
    fn answer(&mut self, call: Call, outcome: Outcome) -> Result<(), TestCaseError> {
        let error = || WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None };
        let result = if outcome == Outcome::Done { Ok(None) } else { Err(error()) };
        match call.kind {
            WsRequestType::StoreRead => {
                let value = self.store[call.at].clone();
                let result = result.map(|_: Option<Value>| value.map(|value| json!({ "revision": 1, "value": model::persistence::stored(json!(value)) })));
                self.s.apply(Output::Reply { call: call.id, result });
                let waits = !call.stale && !self.settled[call.at] && !(call.at == CHAT && self.editing);
                if waits && outcome == Outcome::Done {
                    self.text[call.at] = self.store[call.at].clone().unwrap_or_default();
                    self.settled[call.at] = true;
                }
            }
            _ => {
                if outcome != Outcome::Refused {
                    self.store[call.at] = call.value;
                }
                self.s.apply(Output::Reply { call: call.id, result });
            }
        }
        Ok(())
    }

    /// Nothing on the wire is answered any more.
    fn hang_up(&mut self, carried_out: bool) {
        for call in std::mem::take(&mut self.wire) {
            if carried_out && call.kind != WsRequestType::StoreRead {
                self.store[call.at] = call.value;
            }
        }
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Type(at) if self.open[*at] => self.type_letter(*at),
            Step::Empty(at) if self.open[*at] && !self.text[*at].is_empty() => {
                self.s.draft_mut(&host(*at)).edit.clear();
                self.s.composer_changed(&host(*at));
                self.text[*at].clear();
                self.settled[*at] = true;
                // Clearing an edited message leaves the draft that was stored before it.
                if !(*at == CHAT && self.editing) {
                    self.mark(*at, Letter::Draft, Letter::Gone);
                    self.mark(*at, Letter::Stored, Letter::Gone);
                }
            }
            Step::EditMessage if self.open[CHAT] && !self.editing => {
                self.s.composer_draft_seeded(&host(CHAT));
                self.s.draft_mut(&host(CHAT)).edit.clear();
                self.text[CHAT].clear();
                self.editing = true;
                self.mark(CHAT, Letter::Draft, Letter::Stored);
                self.mark(CHAT, Letter::Gone, Letter::Stored);
                self.type_letter(CHAT);
            }
            Step::Toggle(at) => {
                self.open[*at] = !self.open[*at];
                if *at == CHAT {
                    if self.open[CHAT] {
                        self.s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
                    } else {
                        let tab = self.chat_tab().expect("the chat's tab");
                        self.s.session.workspace.close(&tab);
                        if std::mem::take(&mut self.editing) {
                            self.text[CHAT].clear();
                            self.settled[CHAT] = false;
                            self.wire.iter_mut().filter(|call| call.at == CHAT).for_each(|call| call.stale = true);
                        }
                    }
                    self.s.sync_chats();
                }
            }
            Step::Answer { which, outcome } if !self.wire.is_empty() => {
                let first = |at: usize| self.wire.iter().position(|call| call.at == at);
                let ready: Vec<usize> = (0..HOSTS).filter_map(first).collect();
                let call = self.wire.remove(ready[which.index(ready.len())]).expect("a call");
                self.answer(call, *outcome)?;
            }
            Step::Wait(tenths) => self.s.now += f64::from(*tenths) / 10.0,
            Step::ReplaceLink { carried_out } => {
                self.hang_up(*carried_out);
                self.s.connect(crate::host::Host::quiet());
            }
            Step::Restart { carried_out } => {
                self.hang_up(*carried_out);
                let now = self.s.now;
                self.s = Self::app();
                self.s.now = now;
                (self.seen, self.open, self.settled, self.editing) = (0, [false; HOSTS], [false; HOSTS], false);
                self.text = Default::default();
                for (letter, (at, kind)) in &mut self.letters {
                    if self.store[*at].as_ref().is_some_and(|text| text.contains(*letter)) {
                        prop_assert!(*kind != Letter::Message, "{letter} of an edited message was stored");
                        *kind = Letter::Stored;
                    }
                }
            }
            _ => {}
        }
        self.frame().map(|_| ())
    }

    /// The composers on screen are drawn, and the app polls. Returns when it wants to again.
    fn frame(&mut self) -> Result<Option<f64>, TestCaseError> {
        *self.s.session.composer.attach.shown.borrow_mut() = (0..HOSTS).filter(|at| self.open[*at]).map(host).collect();
        let next = self.s.composer_drafts_tick();
        prop_assert!(next.is_none_or(|next| next > self.s.now), "polls again at once: {next:?}");
        for command in &self.s.session.sync.sent[self.seen..] {
            let Command::Call { call, kind, payload, .. } = command else { continue };
            let key = payload.get("key").and_then(Value::as_str).unwrap_or_default();
            let at = if key.contains("chat-draft/") {
                CHAT
            } else if key.contains("last-launch-draft/") {
                1 - CHAT
            } else {
                continue;
            };
            let value = payload.get("value").cloned().map(model::persistence::unwrap_stored);
            let value = value.and_then(|value| value.as_str().map(str::to_owned));
            prop_assert!(!self.wire.iter().any(|other| other.at == at && other.kind != WsRequestType::StoreRead && *kind != WsRequestType::StoreRead), "two writes at a time");
            for letter in value.iter().flat_map(|value| value.chars()) {
                let (of, kind) = self.letters[&letter];
                prop_assert!(of == at && kind != Letter::Message, "{letter} is {kind:?} of {of}, stored for {at}");
            }
            self.wire.push_back(Call { id: *call, at, kind: *kind, value, stale: false });
        }
        self.seen = self.s.session.sync.sent.len();
        for at in 0..HOSTS {
            prop_assert_eq!(self.memory(at), self.text[at].as_str(), "composer {}", at);
            for letter in self.text[at].chars() {
                prop_assert!(self.letters[&letter].1 != Letter::Gone, "{letter} came back");
            }
        }
        Ok(next)
    }

    /// The store answers everything, and the app polls only when it asked to.
    fn settle(&mut self) -> Result<(), TestCaseError> {
        for _ in 0..40 {
            if let Some(call) = self.wire.pop_front() {
                self.answer(call, Outcome::Done)?;
                self.frame()?;
            } else if let Some(next) = self.frame()? {
                self.s.now = next;
            } else if self.wire.is_empty() {
                return Ok(());
            }
        }
        Err(TestCaseError::fail("it never comes to rest"))
    }

    fn check_stored(&self) -> Result<(), TestCaseError> {
        for at in 0..HOSTS {
            // A composer that was never on screen since the start knows nothing yet.
            if self.settled[at] && !(at == CHAT && self.editing) {
                prop_assert_eq!(self.store[at].as_deref().unwrap_or_default(), self.text[at].as_str(), "the stored draft of {}", at);
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Whatever fails: a draft stays in its composer, its stored copy catches up once the store
    /// answers, a new start brings that copy back, a draft that was cleared or sent stays gone,
    /// and a message that is being edited is never stored as a draft.
    #[test]
    fn a_draft_is_stored_until_it_is_cleared_or_sent(
        stored in any::<[bool; HOSTS]>(),
        steps in prop::collection::vec(step(), 1..50),
    ) {
        let mut world = World::new(stored);
        world.step(&Step::Toggle(CHAT))?;
        world.step(&Step::Toggle(1 - CHAT))?;
        for step in &steps {
            world.step(step)?;
        }
        world.settle()?;
        world.check_stored()?;
        let stored = world.store.clone();
        world.step(&Step::Restart { carried_out: true })?;
        for at in 0..HOSTS {
            world.step(&Step::Toggle(at))?;
        }
        world.settle()?;
        for (at, stored) in stored.iter().enumerate() {
            prop_assert_eq!(world.memory(at), stored.as_deref().unwrap_or_default(), "after a new start");
        }
    }
}
