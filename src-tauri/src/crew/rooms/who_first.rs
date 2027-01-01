//! Who goes first, and why somebody waits. The whole rule is here:
//!
//! 1. A member's own chat never waits and is not counted.
//! 2. A chat runs one turn. In its other chats a member runs [`PER_MEMBER`]
//!    turns at once, and the host as many as its memory allows ([`most_with`]).
//! 3. What a person asked for goes before what the host starts by itself. Among
//!    equals the oldest goes first.
//! 4. What the host starts by itself (work from teammates, own ideas, news of
//!    sub-agents) leaves one place free, of its member's and of the host's, so
//!    it is never what a person's message waits for. Who only heard a message of
//!    a group and may pass, and does not lead it, leaves one free on the host
//!    too, but may take the second place of its member: who works somewhere else
//!    still hears the group. Only for the host does such a turn wait. When its
//!    member has no place (it works in this very chat, runs [`PER_MEMBER`] turns,
//!    or does one thing at a time and is busy) or is paused, it is let go, and
//!    the message is read with the next turn. Who still decides on the message
//!    before it is not at work, and hears each one after that in its own turn.
//! 5. A turn that waits for the person does not count: it gave its place back.
//!    With the answer it goes on at once, before all that is queued, and there
//!    may be more at work than the limit until one of them is done.
//! 6. A member that does one thing at a time runs one turn. Its own chat counts
//!    then, and so does a turn that waits for the person. What a person writes
//!    in the own chat still never waits.
//! 7. A round of a job that goes on by itself (`super::works`) takes a place in
//!    every chat, also in the member's own one: rule 1 is for what a person
//!    writes, not for ten jobs at night.
//!
//! Nothing here ends anything. The engine asks for each turn that waits, in
//! this order, and again when a place gets free (`super::engine`, `places`).

use crate::crew::place::Place;

/// How many turns a member runs at once besides its own chat.
const PER_MEMBER: usize = 2;

const GIB: u64 = 1 << 30;

/// How many turns outside the members' own chats run at once with `memory`
/// bytes. Fewer than there may be open agents
/// ([`crate::crew::open_agents`]), so a chat that just worked stays open.
pub(crate) const fn most_with(memory: Option<u64>) -> usize {
    match memory {
        Some(bytes) if bytes <= 8 * GIB => 2,
        Some(bytes) if bytes > 16 * GIB => 6,
        Some(_) | None => 3,
    }
}

/// A turn that wants to start.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ask<'a> {
    pub(crate) member: &'a str,
    pub(crate) place: &'a Place,
    /// A person asked for it, not the host.
    pub(crate) by_person: bool,
    /// Its member only heard a message of a group that names nobody.
    pub(crate) only_hears: bool,
    /// Its member does one thing at a time.
    pub(crate) one_at_a_time: bool,
    /// It is a round of a job that goes on by itself.
    pub(crate) is_round: bool,
}

/// A chat that runs a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AtWork {
    pub(crate) member: String,
    pub(crate) place: Place,
    /// It asked the person something, and cannot go on before the answer.
    pub(crate) waits_for_person: bool,
    /// See [`Ask::is_round`].
    pub(crate) is_round: bool,
}

impl AtWork {
    /// Whether it takes one of the host's places.
    pub(crate) fn takes_a_place(&self) -> bool {
        !self.waits_for_person && (self.is_round || !self.place.is_personal())
    }
}

/// Why a turn has to wait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Blocked {
    /// Its member works there.
    Member(Place),
    /// This many are at work on the host.
    Host { working: usize },
}

/// Puts `waiting`, the oldest first, in the order they are asked.
pub(crate) fn in_order<T>(waiting: &mut [T], by_person: impl Fn(&T) -> bool) {
    // Keeps the order of equals.
    waiting.sort_by_key(|turn| !by_person(turn));
}

/// Whether `ask` may start beside what is `at_work`, on a host that takes
/// `most` turns at once.
pub(crate) fn may_start(ask: &Ask<'_>, at_work: &[AtWork], most: usize) -> Result<(), Blocked> {
    let its: Vec<&AtWork> = at_work
        .iter()
        .filter(|work| work.member == ask.member)
        .collect();
    if its.iter().any(|work| work.place == *ask.place) {
        return Err(Blocked::Member(ask.place.clone()));
    }
    let is_own_chat = ask.place.is_personal() && !ask.is_round;
    if is_own_chat && (ask.by_person || !ask.one_at_a_time) {
        return Ok(());
    }

    // One place is for everybody, or what the host starts would never run
    // where there is only one.
    let may_take = |limit: usize, leaves_one: bool| {
        let left_free = usize::from(leaves_one);
        limit.saturating_sub(left_free).max(1)
    };

    let limit = if ask.one_at_a_time { 1 } else { PER_MEMBER };
    let counted: Vec<&Place> = its
        .iter()
        .filter(|work| ask.one_at_a_time || work.takes_a_place())
        .map(|work| &work.place)
        .collect();
    if counted.len() >= may_take(limit, !ask.by_person) {
        // The same one each time, so the reason does not change by itself.
        let named = counted.into_iter().min_by_key(|place| named_first(place));
        return Err(Blocked::Member(named.unwrap_or(ask.place).clone()));
    }

    let working = at_work.iter().filter(|work| work.takes_a_place()).count();
    let leaves_one = !ask.by_person || ask.only_hears;
    if !is_own_chat && working >= may_take(most, leaves_one) {
        return Err(Blocked::Host { working });
    }
    Ok(())
}

/// Which of several places to name: one that tells the reader the most.
fn named_first(place: &Place) -> (u8, Option<&str>) {
    let rank = match place {
        Place::Group { .. } => 0,
        Place::Teammates => 1,
        Place::Initiative => 2,
        Place::Personal => 3,
    };
    (rank, place.group())
}

#[cfg(test)]
#[path = "who_first_tests.rs"]
mod tests;
