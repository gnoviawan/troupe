//! The places at work: how many turns run at once, on this host and of one
//! member. The rule is in [`who_first`]; this knows what is at work, and holds a
//! place for a turn that starts until its chat has it.
//!
//! What starts turns asks here first: the queue, and what the host starts
//! outside it, which is a member's own idea ([`place_for`]) and any turn it
//! sends to a member's chat ([`place_for_turn_in`]). A person's turn in a chat,
//! an edited draft for example, is never refused, but counts. So does one that
//! goes on after an account limit, which would be lost if it was refused.
//!
//! A turn that waits for the person, that its chat does without a turn, or that
//! outlived the time a transcript waits for it, takes no place.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::Notify;

use super::hearing::only_hears;
use super::{RoomsEngine, Turn, Wait};
use crate::crew::place::Place;
use crate::crew::rooms::installed;
use crate::crew::rooms::model::turn_of_chat_turn;
use crate::crew::rooms::who_first::{may_start, Ask, AtWork, Blocked};
use crate::crew::{CrewMember, CrewState, MemberId};

/// Whose turn, and where. A member has one open chat per place.
type Key = (String, Place);

/// Who holds a place for a turn that starts.
#[derive(Debug, Default)]
struct Holders {
    callers: usize,
    is_round: bool,
}

/// The places of turns that start. The last one takes its place while it holds
/// the lock, so two never get the same.
type Held = Arc<Mutex<HashMap<Key, Holders>>>;

#[derive(Default)]
pub(super) struct Places {
    held: Held,
    /// The chats that wait for the person, to see when that changes.
    asking: Mutex<HashSet<String>>,
    /// The chats the host could not start a turn in.
    refused: Mutex<HashSet<String>>,
}

/// A place for one turn. Keep it until the chat has the turn; from then on that
/// counts by itself.
#[derive(Debug)]
pub(crate) struct Taken {
    held: Held,
    key: Key,
    /// The queue, for a turn that did not come from it: somebody may have been
    /// told to wait for a turn that then did not start.
    queue: Option<Arc<Notify>>,
}

impl Drop for Taken {
    fn drop(&mut self) {
        {
            let mut held = self.held.lock();
            if let Some(holders) = held.get_mut(&self.key) {
                holders.callers -= 1;
                if holders.callers == 0 {
                    held.remove(&self.key);
                }
            }
        }
        if let Some(queue) = &self.queue {
            queue.notify_one();
        }
    }
}

impl RoomsEngine {
    /// What works now, or is about to.
    fn at_work(&self, held: &HashMap<Key, Holders>) -> Vec<AtWork> {
        // By place: a chat that a new one replaced may still end its turn.
        let mut at_work: HashMap<Key, AtWork> = HashMap::new();
        for chat in self.sink.at_work() {
            let Some((member, place)) = self.crew.member_and_place(&chat) else {
                continue;
            };
            let waits_for_person = self.relay.waits_for_user(&chat);
            // Elsewhere it makes no difference.
            let is_round = place.is_personal() && self.is_in_round(&chat);
            at_work
                .entry((member.to_string(), place.clone()))
                .and_modify(|work| {
                    work.waits_for_person &= waits_for_person;
                    work.is_round |= is_round;
                })
                .or_insert_with(|| AtWork {
                    member: member.to_string(),
                    place,
                    waits_for_person,
                    is_round,
                });
        }
        for (key, holders) in held {
            at_work.entry(key.clone()).or_insert_with(|| AtWork {
                member: key.0.clone(),
                place: key.1.clone(),
                waits_for_person: false,
                is_round: holders.is_round,
            });
        }
        at_work.into_values().collect()
    }

    /// Whether `chat` is on a round of a job.
    fn is_in_round(&self, chat: &str) -> bool {
        let root = self.sink.open_root(chat);
        let turn = root.as_deref().and_then(turn_of_chat_turn);
        let turn = turn.and_then(|id| self.store.turn(id).transpose());
        turn.is_some_and(|turn| turn.is_ok_and(|turn| turn.work_id.is_some()))
    }

    /// A place for `turn` of the queue, or for one that did not come from it,
    /// which the host starts by itself.
    fn take(
        &self,
        member: &CrewMember,
        place: &Place,
        turn: Option<&Turn>,
        only_hears: bool,
        queue: Option<Arc<Notify>>,
    ) -> Result<Taken, Blocked> {
        let is_round = turn.is_some_and(|turn| turn.work_id.is_some());
        let mut held = self.places.held.lock();
        let ask = Ask {
            member: &member.id,
            place,
            by_person: turn.is_some_and(Turn::is_by_person),
            only_hears,
            one_at_a_time: member.one_at_a_time,
            is_round,
        };
        may_start(&ask, &self.at_work(&held), self.crew.turns_at_once)?;
        let key = (member.id.clone(), place.clone());
        let holders = held.entry(key.clone()).or_default();
        holders.callers += 1;
        holders.is_round |= is_round;
        Ok(Taken {
            held: Arc::clone(&self.places.held),
            key,
            queue,
        })
    }

    /// A place for `turn`, which is the queue's, or why it waits.
    pub(super) fn take_place(
        &self,
        crew: &CrewState,
        member: &CrewMember,
        turn: &Turn,
        place: &Place,
    ) -> Result<Taken, Wait> {
        let chat = crew.chat_in(member, place);
        let taken = if chat.is_some_and(|chat| self.sink.is_busy(chat)) {
            Err(Blocked::Member(place.clone()))
        } else {
            self.take(member, place, Some(turn), only_hears(crew, turn), None)
        };
        taken.map_err(|blocked| match blocked {
            Blocked::Host { working } => Wait::for_the_host(working),
            Blocked::Member(place) => Wait::for_place(may_name(crew, turn, place)),
        })
    }

    /// How many are at work besides the turn that `member` has in `place`.
    pub(super) fn at_work_beside(&self, member: &str, place: &Place) -> usize {
        let at_work = self.at_work(&self.places.held.lock());
        let others = at_work
            .iter()
            .filter(|work| work.member != member || work.place != *place);
        others.filter(|work| work.takes_a_place()).count()
    }

    /// A place for a turn the host starts for `member` in `place` outside the
    /// queue. `None` when the member is at work there already: the turn goes on
    /// with that, or its chat refuses it.
    fn take_outside_queue(
        &self,
        member: &CrewMember,
        place: &Place,
    ) -> Result<Option<Taken>, Blocked> {
        let is_there = {
            let at_work = self.at_work(&self.places.held.lock());
            let mut there = at_work.iter();
            there.any(|work| work.member == member.id && work.place == *place)
        };
        if is_there {
            return Ok(None);
        }
        let queue = Some(Arc::clone(&self.due));
        self.take(member, place, None, false, queue).map(Some)
    }

    /// Whether `chat` waits for the person may have changed. One that does gave
    /// its place back.
    pub(super) fn asking_changed(&self, chat: &str) {
        if !self.is_member_chat(chat) {
            return;
        }
        let asks = self.relay.waits_for_user(chat);
        let changed = {
            let mut asking = self.places.asking.lock();
            if asks {
                asking.insert(chat.to_string())
            } else {
                asking.remove(chat)
            }
        };
        if changed {
            log::debug!("[crew-rooms] a chat waits for the user: {asks}");
            self.wake();
        }
    }

    /// Tries the sub-agents' news again that found no place, after the queue
    /// took what it can.
    pub(super) fn wake_refused(&self) {
        let refused = std::mem::take(&mut *self.places.refused.lock());
        if refused.is_empty() {
            return;
        }
        let Some(subagents) = crate::acp::orchestrator::installed() else {
            return;
        };
        for chat in refused {
            // It asks for its place again, and is back here without one.
            subagents.on_prompt_resolved(&chat);
        }
    }
}

/// `place`, which keeps `turn` waiting, when who reads the turn may know of it:
/// it is the turn's own group, or one that does not keep to itself.
fn may_name(crew: &CrewState, turn: &Turn, place: Place) -> Option<Place> {
    let Some(id) = place.group() else {
        return Some(place);
    };
    let is_own = turn.group_id.as_deref() == Some(id);
    let is_open = crew.group(id).is_some_and(|group| !group.keeps_to_itself);
    (is_own || is_open).then_some(place)
}

/// No place for a turn the host wants to start. It waits, or is not begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoPlace;

/// A place for what `member` begins by itself in `place`, before anything else
/// is done for it. `None` when no transcripts are installed, or as
/// [`RoomsEngine::take_outside_queue`] says.
pub(crate) fn place_for(member: &MemberId, place: &Place) -> Result<Option<Taken>, NoPlace> {
    let Some(rooms) = installed() else {
        return Ok(None);
    };
    let crew = rooms.crew.state();
    let Some(member) = crew.member(member.as_str()) else {
        return Ok(None);
    };
    rooms.take_outside_queue(member, place).map_err(|blocked| {
        log::info!(
            "[crew-rooms] the host starts nothing for {} now: {blocked:?}",
            member.id
        );
        NoPlace
    })
}

/// A place for a turn the host is about to start in `chat`, whose starter tries
/// again when it is refused. `None` for a chat that needs none.
pub(crate) fn place_for_turn_in(chat: &str) -> Result<Option<Taken>, NoPlace> {
    let seat = installed().and_then(|rooms| {
        let (member, place) = rooms.crew.member_and_place(chat)?;
        Some((rooms, member, place))
    });
    let Some((rooms, member, place)) = seat else {
        return Ok(None);
    };
    let taken = place_for(&member, &place);
    if taken.is_err() {
        rooms.places.refused.lock().insert(chat.to_string());
    }
    taken
}
