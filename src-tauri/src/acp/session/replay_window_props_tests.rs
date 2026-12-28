//! Property test for the turns, reopens and closes of a session, from 410edc5f3 (#698) (#3012).

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ContentBlock, ContentChunk, SessionUpdate, TextContent};
use parking_lot::Mutex;
use proptest::prelude::*;
use proptest::sample::Index;

use super::replay_import::ImportStep;
use super::{ClosingReservation, DriverState, ReopenRefused, ReopenReservation, ReplayWindowGuard};

const CHATS: [&str; 2] = ["one", "two"];

#[derive(Clone, Debug)]
enum Step {
    Prompt(usize),
    /// The task of a turn ends, also one whose turn a close has ended already.
    EndTurn(Index),
    /// The user opens the chat again.
    Reopen(usize),
    /// Its request goes to the agent; `true` when it imports the history.
    Send(Index, bool),
    /// The agent has answered it.
    Answer(Index),
    Close(usize),
    /// The agent has answered the close, or did not in time.
    Clean(Index),
    /// The close is over.
    Closed(Index),
    /// The agent says something in the chat.
    Update(usize),
}

fn a_step() -> impl Strategy<Value = Step> {
    let chat = || 0..CHATS.len();
    let which = any::<Index>;
    prop_oneof![
        3 => chat().prop_map(Step::Prompt),
        2 => which().prop_map(Step::EndTurn),
        3 => chat().prop_map(Step::Reopen),
        3 => (which(), prop::bool::weighted(0.3)).prop_map(|(at, import)| Step::Send(at, import)),
        2 => which().prop_map(Step::Answer),
        2 => chat().prop_map(Step::Close),
        2 => which().prop_map(Step::Clean),
        2 => which().prop_map(Step::Closed),
        4 => chat().prop_map(Step::Update),
    ]
}

struct Reopen {
    chat: usize,
    /// How often the chat had been closed when it began.
    closes: usize,
    /// Dropped before the reservation, as in the manager.
    window: Option<(ReplayWindowGuard, bool)>,
    reservation: ReopenReservation,
}

struct Turn {
    chat: usize,
    number: u64,
    /// No close has ended it.
    runs: bool,
}

struct Close {
    chat: usize,
    _reserved: ClosingReservation,
}

#[derive(Default)]
struct World {
    state: Arc<Mutex<DriverState>>,
    reopens: Vec<Reopen>,
    turns: Vec<Turn>,
    closing: Vec<Close>,
    closes: [usize; CHATS.len()],
}

impl World {
    fn runs(&self, chat: usize) -> bool {
        self.turns.iter().any(|turn| turn.chat == chat && turn.runs)
    }

    fn reopening(&self, chat: usize) -> bool {
        self.reopens.iter().any(|reopen| reopen.chat == chat)
    }

    /// The windows of the chat; `true` for one that imports.
    fn windows(&self, chat: usize) -> Vec<bool> {
        let of_chat = self.reopens.iter().filter(|reopen| reopen.chat == chat);
        of_chat
            .filter_map(|reopen| reopen.window.as_ref().map(|(_, import)| *import))
            .collect()
    }

    fn is_closing(&self, chat: usize) -> bool {
        self.closing.iter().any(|close| close.chat == chat)
    }

    fn step(&mut self, step: &Step) -> Result<(), TestCaseError> {
        match step {
            Step::Prompt(chat) => {
                let free = !self.runs(*chat) && !self.reopening(*chat) && !self.is_closing(*chat);
                let turn = self.state.lock().try_begin_turn(CHATS[*chat]);
                prop_assert_eq!(turn.is_some(), free, "a prompt in {}", chat);
                if let Some(turn) = turn {
                    self.turns.push(Turn {
                        chat: *chat,
                        number: turn.number,
                        runs: true,
                    });
                }
            }
            Step::EndTurn(at) => {
                if self.turns.is_empty() {
                    return Ok(());
                }
                let turn = self.turns.remove(at.index(self.turns.len()));
                let ended = self
                    .state
                    .lock()
                    .finish_own_turn(CHATS[turn.chat], turn.number);
                prop_assert_eq!(
                    ended.is_none(),
                    !turn.runs && self.runs(turn.chat),
                    "its turn is a later one's"
                );
            }
            Step::Reopen(chat) => {
                let refused = if self.is_closing(*chat) {
                    Some(ReopenRefused::Closing)
                } else {
                    self.runs(*chat).then_some(ReopenRefused::TurnActive)
                };
                match ReopenReservation::try_new(Arc::clone(&self.state), CHATS[*chat].to_string())
                {
                    Ok(reservation) => {
                        prop_assert_eq!(None, refused, "a reopen of {}", chat);
                        self.reopens.push(Reopen {
                            chat: *chat,
                            closes: self.closes[*chat],
                            window: None,
                            reservation,
                        });
                    }
                    Err(refusal) => prop_assert_eq!(Some(refusal), refused, "a reopen of {}", chat),
                }
            }
            Step::Send(at, import) => {
                let waiting: Vec<usize> = (0..self.reopens.len())
                    .filter(|at| self.reopens[*at].window.is_none())
                    .collect();
                if waiting.is_empty() {
                    return Ok(());
                }
                let at = *at.get(&waiting);
                let chat = self.reopens[at].chat;
                let (state, id) = (Arc::clone(&self.state), CHATS[chat].to_string());
                let guard = if *import {
                    ReplayWindowGuard::try_new_importing(state, id)
                } else {
                    ReplayWindowGuard::try_new(state, id)
                };
                let open = self.windows(chat);
                // No turn runs beside a reopen. An import has its window for itself.
                prop_assert_eq!(
                    guard.is_some(),
                    if *import {
                        open.is_empty()
                    } else {
                        !open.contains(&true)
                    },
                    "a window of {}",
                    chat
                );
                match guard {
                    Some(guard) => self.reopens[at].window = Some((guard, *import)),
                    None => drop(self.reopens.remove(at)),
                }
            }
            Step::Answer(at) => {
                if self.reopens.is_empty() {
                    return Ok(());
                }
                let mut reopen = self.reopens.remove(at.index(self.reopens.len()));
                drop(reopen.window.take());
                let closed = self.closes[reopen.chat] != reopen.closes;
                prop_assert_eq!(
                    reopen.reservation.settle(Ok(())).is_err(),
                    closed,
                    "a reopen that a close overtook fails"
                );
            }
            Step::Close(chat) => {
                let reserved =
                    ClosingReservation::new(Arc::clone(&self.state), CHATS[*chat].to_string());
                self.closing.push(Close {
                    chat: *chat,
                    _reserved: reserved,
                });
            }
            Step::Clean(at) => {
                if self.closing.is_empty() {
                    return Ok(());
                }
                let chat = at.get(&self.closing).chat;
                drop(self.state.lock().begin_close_session(CHATS[chat]));
                self.closes[chat] += 1;
                self.turns
                    .iter_mut()
                    .filter(|turn| turn.chat == chat)
                    .for_each(|turn| turn.runs = false);
            }
            Step::Closed(at) => {
                if !self.closing.is_empty() {
                    self.closing.remove(at.index(self.closing.len()));
                }
            }
            Step::Update(chat) => self.update(*chat)?,
        }
        for (chat, id) in CHATS.iter().enumerate() {
            prop_assert_eq!(
                self.state.lock().is_turn_active(id),
                self.runs(chat),
                "a turn in {}",
                chat
            );
        }
        Ok(())
    }

    /// As the driver does with each update (`handle_session_notification`).
    fn update(&self, chat: usize) -> Result<(), TestCaseError> {
        let windows = self.windows(chat);
        let mut state = self.state.lock();
        let replayed = if state.is_import_window(CHATS[chat]) {
            prop_assert_eq!(&windows, &[true], "{} imports", chat);
            let text = ContentBlock::Text(TextContent::new("again"));
            let update = SessionUpdate::AgentMessageChunk(ContentChunk::new(text));
            let steps = state.import_push(CHATS[chat], update.clone());
            prop_assert_eq!(
                steps,
                Some(vec![ImportStep::Update(Box::new(update))]),
                "{} imports it once",
                chat
            );
            true
        } else {
            prop_assert!(!windows.contains(&true), "{} forgets its import", chat);
            state.note_replayed_update(CHATS[chat])
        };
        drop(state);
        prop_assert_eq!(replayed, !windows.is_empty(), "an update in {}", chat);
        prop_assert!(
            !(replayed && self.runs(chat)),
            "what a turn says in {} is dropped",
            chat
        );
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    /// What the agent sends while it replays a chat is dropped, or imported once, and never a word
    /// of a turn. For that no turn starts while the chat is reopened or closed, and no reopen while
    /// a turn runs. A reopen that a close overtakes fails, and once all is over the chat is free.
    #[test]
    fn a_replay_and_a_turn_never_meet(steps in prop::collection::vec(a_step(), 1..60)) {
        let mut world = World::default();
        for step in &steps {
            world.step(step)?;
        }
        while !world.reopens.is_empty() {
            let reopen = world.reopens.remove(0);
            drop(reopen);
        }
        world.closing.clear();
        for turn in std::mem::take(&mut world.turns) {
            drop(world.state.lock().finish_own_turn(CHATS[turn.chat], turn.number));
        }
        for chat in 0..CHATS.len() {
            world.step(&Step::Update(chat))?;
            world.step(&Step::Prompt(chat))?;
        }
    }
}
