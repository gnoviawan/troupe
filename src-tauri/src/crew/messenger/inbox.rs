//! Brings what the person wrote to whom it is for, as a turn in the chat they
//! have now.
//!
//! What came in was saved by the [`reader`](super::reader) and waits in the
//! store. This looks at it whenever something came or ended: [`sort`] finds out
//! for whom each message is, and a [`Delivery`](deliver::Delivery) takes what
//! waits for one teammate there, one turn at a time. What comes while somebody
//! is at work waits and goes as one turn after that.
//!
//! Nothing is handed over twice. A turn has the number of its first message in
//! its id, which is saved with its messages before it begins, and they are taken
//! out of the store the moment the agent has them, before it does anything. So
//! after a restart a turn that still has messages in the store never began and
//! begins now, and one that has none was cut off: the person is told, and
//! decides whether to ask again.
//!
//! The deliveries are tasks of their own. They go on when the messenger is
//! connected again, and end with the host.
//!
//! The tests are beside the crew that gets the messages:
//! `crew/rooms/engine/from_phone_tests.rs` and `phone_turns_tests.rs`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::asks::{Asks, Questions};
use super::letter::message;
use super::link::{plain, Messenger};
use super::routing::{is_gone, name_of, To};
use super::store::{self, About, Inbound, Link, MessengerStore, Parcel, Say};
use super::{now, words, Courier, Mark, MessageRef, Out};
use crate::crew::from_phone;
use crate::crew::rooms::{self, Own, RoomsEngine};
use crate::crew::CrewState;

mod deliver;
mod sort;

use deliver::Delivery;

/// How soon a chat that is busy is looked at again.
const SOON: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 2000 });
/// How soon after something failed, and how often to look for what waited too
/// long.
const LATER: Duration = Duration::from_secs(60);
/// The most words and files of one turn. What is more goes with the next one.
const MAX_TEXT: usize = 64 * 1024;
const MAX_FILES: usize = 20;

/// What the [`Messenger`] keeps of the deliveries. It outlives the connection.
#[derive(Default)]
pub(super) struct Queue {
    changed: Notify,
    /// The turns that begin or run, by [`To::key`].
    working: Mutex<HashMap<String, Working>>,
    pub(super) questions: Questions,
}

struct Working {
    turn_id: String,
    cancel: CancellationToken,
}

impl Queue {
    /// Something came in or ended.
    pub(super) fn look(&self) {
        self.changed.notify_one();
    }

    fn is_working(&self, key: &str) -> bool {
        self.working.lock().contains_key(key)
    }

    fn has_turn(&self, turn_id: &str) -> bool {
        let working = self.working.lock();
        working.values().any(|work| work.turn_id == turn_id)
    }

    /// For whom the turn is that begins or runs.
    fn is_turn_of(&self, turn_id: &str) -> Option<String> {
        let working = self.working.lock();
        let mut all = working.iter();
        all.find_map(|(key, work)| (work.turn_id == turn_id).then(|| key.clone()))
    }

    fn keys(&self) -> Vec<String> {
        self.working.lock().keys().cloned().collect()
    }

    fn cancel(&self, key: &str) -> bool {
        let working = self.working.lock();
        let found = working.get(key).map(|work| work.cancel.cancel());
        found.is_some()
    }
}

/// Frees its place in the queue, however the delivery ended.
struct Place {
    messenger: Arc<Messenger>,
    key: String,
}

impl Drop for Place {
    fn drop(&mut self) {
        let queue = &self.messenger.queue;
        queue.working.lock().remove(&self.key);
        queue.look();
    }
}

/// The task beside the reader.
#[derive(Clone)]
pub(super) struct Inbox {
    messenger: Arc<Messenger>,
    courier: Arc<dyn Courier>,
}

impl Inbox {
    pub(super) fn new(messenger: Arc<Messenger>, courier: Arc<dyn Courier>) -> Self {
        Self { messenger, courier }
    }

    /// Never ends by itself.
    pub(super) async fn run(self) {
        loop {
            let pause = self.look().unwrap_or_else(|error| {
                log::error!("[crew-messenger] what waits cannot be read: {error:?}");
                LATER
            });
            tokio::select! {
                () = self.messenger.queue.changed.notified() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    /// Looks through all there is once, and answers when to look again at the
    /// latest.
    fn look(&self) -> store::Result<Duration> {
        let Ok(store) = self.messenger.store() else {
            return Ok(LATER);
        };
        let Some(link) = store.link()? else {
            return Ok(LATER);
        };
        // The crew may not be ready yet after a start, or get ready to stop.
        let rooms = rooms::installed().filter(|rooms| rooms.takes_from_phone());
        let Some(rooms) = rooms else {
            return Ok(SOON);
        };
        let round = Round {
            inbox: self,
            store,
            link,
            crew: rooms.crew_now(),
            rooms,
            now: now(),
        };
        round.give_up()?;
        // What goes wrong with these keeps no message from the crew.
        let asks = round.asks().go_round().unwrap_or_else(|error| {
            log::error!("[crew-messenger] what the crew asks cannot be told: {error:?}");
            None
        });
        // The administrator allows only looking: nothing from outside begins.
        if self.messenger.host.policy.forces_view_only() {
            return Ok(asks.unwrap_or(LATER));
        }
        round.go_on()?;
        let album = round.sort()?;
        let is_busy = round.begin()?;
        let soon = is_busy.then_some(SOON);
        let next = album.into_iter().chain(soon).chain(asks).min();
        Ok(next.unwrap_or(LATER))
    }
}

/// One look through all that waits.
struct Round<'a> {
    inbox: &'a Inbox,
    store: &'a MessengerStore,
    link: Link,
    rooms: Arc<RoomsEngine>,
    crew: CrewState,
    now: i64,
}

impl Round<'_> {
    fn queue(&self) -> &Queue {
        &self.inbox.messenger.queue
    }

    fn asks(&self) -> Asks<'_> {
        Asks {
            messenger: &self.inbox.messenger,
            courier: &self.inbox.courier,
            store: self.store,
            link: &self.link,
            rooms: &self.rooms,
            crew: &self.crew,
            now: self.now,
        }
    }

    /// What the person calls whoever `to` is.
    fn name(&self, to: &To) -> String {
        name(to, &self.crew)
    }

    fn post(&self, say: &Say) -> store::Result<()> {
        self.store
            .post(&say.id, &say.parcel, &say.about, self.now)
            .map(drop)
    }

    /// Ends what waited for a day, and says so once for each one it was for.
    fn give_up(&self) -> store::Result<()> {
        let old = self.store.given_up(self.now)?;
        let mut left = &old[..];
        while let Some(first) = left.first() {
            // Those for one behind each other are told of together.
            let count = left.iter().take_while(|one| one.to == first.to).count();
            let (these, rest) = left.split_at(count);
            left = rest;
            let written: Vec<_> = these.iter().filter_map(|one| message(&one.what)).collect();
            let to = first.to.as_deref().map(To::of_key);
            let who = to.as_ref().map(|to| self.name(to));
            let say = written.last().map(|last| {
                let words = words::gave_up(who.as_deref(), written.len());
                let id = format!("late:{}", first.mark.0);
                say(id, &words, to.as_ref(), Some(&last.message))
            });
            self.store
                .finish_with(&marks(these), say.as_ref(), self.now)?;
        }
        Ok(())
    }

    /// The turns that are not over and that nobody works on here: the host was
    /// stopped before them or in the middle.
    fn go_on(&self) -> store::Result<()> {
        for begun in self.store.begun()? {
            let to = To::of_key(&begun.to);
            if self.queue().has_turn(&begun.turn_id) || self.queue().is_working(&begun.to) {
                continue;
            }
            if begun.messages.is_empty() {
                let words = words::was_cut_off(&self.name(&to));
                let say = say(format!("end:{}", begun.turn_id), &words, Some(&to), None);
                self.store.turn_over(&begun.turn_id, Some(&say), self.now)?;
            } else {
                self.start(to, begun.turn_id, begun.messages);
            }
        }
        Ok(())
    }

    /// Begins a turn for everybody who is free and for whom something waits.
    /// Answers whether something waits for somebody who is not.
    fn begin(&self) -> store::Result<bool> {
        let mut is_busy = false;
        for key in self.store.awaited()? {
            if self.queue().is_working(&key) || self.queue().questions.is_answering(&key) {
                // Its end wakes this.
                continue;
            }
            let to = To::of_key(&key);
            let mut messages = self.store.waiting_for(&key)?;
            let Some(first) = messages.first().map(|first| first.mark) else {
                continue;
            };
            if let Some(nobody) = is_gone(&to, &self.crew) {
                let id = format!("nobody:{}", first.0);
                let say = say(id, &words::nobody(&nobody), None, answers(&messages));
                self.store
                    .finish_with(&marks(&messages), Some(&say), self.now)?;
                continue;
            }
            if let To::Member(id) = &to {
                match self.rooms.own_chat_of(id) {
                    Own::Free => {}
                    Own::AtWork => {
                        is_busy = true;
                        continue;
                    }
                    Own::WaitsForUser => {
                        self.to_one_who_asks(&to, id, &messages)?;
                        is_busy = true;
                        continue;
                    }
                    Own::AtLimit(at) => {
                        self.post(&at_limit(&to, &self.name(&to), at, self.now))?;
                        is_busy = true;
                        continue;
                    }
                }
            }
            messages.truncate(in_one_turn(&messages, matches!(to, To::Group { .. })));
            let turn_id = from_phone::turn_id(self.link.kind, &self.link.contact.id.0, first.0);
            if self.store.begin(&marks(&messages), &turn_id)? {
                self.start(to, turn_id, messages);
            }
        }
        Ok(is_busy)
    }

    /// `messages` are for `to`, the own chat of the teammate `member`, which
    /// waits for the person: it asked something, or wants to do something. The
    /// first one may be the answer. If not, it waits, and the person is told so
    /// once.
    fn to_one_who_asks(&self, to: &To, member: &str, messages: &[Inbound]) -> store::Result<()> {
        let member = self.crew.member(member);
        let chat = member.and_then(|member| member.chat_id.as_deref());
        let (Some(first), Some(chat)) = (messages.first(), chat) else {
            return Ok(());
        };
        let asks = self.asks();
        if asks.answer_with(chat, &to.key(), messages)? {
            return Ok(());
        }
        let id = format!("waits:{}", first.mark.0);
        let words = words::waits_for_answer(&self.name(to), asks.was_told_in(chat)?);
        self.post(&say(id, &words, Some(to), answers(messages)))
    }

    fn start(&self, to: To, turn_id: String, messages: Vec<Inbound>) {
        let cancel = CancellationToken::new();
        let key = to.key();
        let working = Working {
            turn_id: turn_id.clone(),
            cancel: cancel.clone(),
        };
        self.queue().working.lock().insert(key.clone(), working);
        let messenger = &self.inbox.messenger;
        let place = Place {
            messenger: Arc::clone(messenger),
            key,
        };
        let delivery = Delivery {
            inbox: self.inbox.clone(),
            rooms: Arc::clone(&self.rooms),
            kind: self.link.kind,
            to,
            turn_id,
            messages,
            cancel,
        };
        messenger.host.runtime.spawn(async move {
            let _place = place;
            delivery.run().await;
        });
    }
}

/// So many of `messages`, which are for one, go in one turn. Each message to a
/// group is one of its own there, with what was sent with it.
fn in_one_turn(messages: &[Inbound], is_group: bool) -> usize {
    let album = |one: &Inbound| {
        let written = message(&one.what)?;
        written.album.clone()
    };
    let first = messages.first().and_then(album);
    let most = if is_group {
        crate::crew::rooms::files::MAX_FILES
    } else {
        MAX_FILES
    };
    let (mut text, mut files) = (0, 0);
    let fits = messages.iter().take_while(|one| {
        if is_group && files + text > 0 && (first.is_none() || album(one) != first) {
            return false;
        }
        if let Some(written) = message(&one.what) {
            text += written.text.len().max(1);
            files += written.files.len();
        }
        text <= MAX_TEXT && files <= most
    });
    fits.count().max(1)
}

fn marks(all: &[Inbound]) -> Vec<Mark> {
    all.iter().map(|one| one.mark).collect()
}

/// The last one that a message can answer.
fn answers(all: &[Inbound]) -> Option<&MessageRef> {
    let mut written = all.iter().rev().filter_map(|one| message(&one.what));
    written.next().map(|written| &written.message)
}

fn name(to: &To, crew: &CrewState) -> String {
    let known = match to {
        To::Member(id) => name_of(id, crew),
        To::Group { id, .. } => crew.group(id).map(|group| group.name.clone()),
    };
    known.unwrap_or_else(|| "Your crew".to_string())
}

/// `words`, once under `id`, about `to` and under what they answer.
fn say(id: String, words: &str, to: Option<&To>, answers: Option<&MessageRef>) -> Say {
    Say {
        id,
        parcel: Parcel::Message(Out {
            answers: answers.cloned(),
            ..plain(words)
        }),
        about: About {
            to: to.map(To::key),
            ..About::default()
        },
    }
}

fn at_limit(to: &To, who: &str, at: u64, now: i64) -> Say {
    let id = format!("limit:{}:{at}", to.key());
    say(id, &words::can_go_on(who, at, now), Some(to), None)
}
