//! Whether a member still tidies its notes.
//!
//! A turn that tidies can break off: at the account's limit, at a Stop, or with
//! the host. The agent has the request before it all the same. So whatever the
//! person writes next in the member's own chat, "go on" or anything else, is
//! answered by the rules of tidying too ([`super::change`]), until an answer to
//! the person comes to its end. That outlasts the host.

use std::collections::BTreeSet;

use super::Hire;
use crate::crew::place::Place;
use crate::crew::skills::Said;
use crate::crew::store::CrewStore;
use crate::crew::tidy::is_tidy_turn;
use troupe_protocol::ws::CrewNoteFrom;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tidying {
    No,
    /// The person pressed the button for this turn.
    Asked,
    /// It broke off, and the person wrote something since.
    Unfinished,
}

impl CrewStore {
    /// Whether the member tidies in the turn of `from`, which it answers in
    /// `place`. The person wrote or sent `said` for it.
    pub(super) fn tidying(
        &self,
        hire: &Hire,
        place: &Place,
        from: &CrewNoteFrom,
        said: Option<&Said>,
    ) -> Tidying {
        let turns = [&from.turn_id, &from.goes_on_with];
        if turns.into_iter().flatten().any(|turn| is_tidy_turn(turn)) {
            return Tidying::Asked;
        }
        let is_to_person = place.is_personal() && said.is_some_and(Said::is_of_user);
        if is_to_person && self.remembered.held.lock().saved.tidying.contains(hire) {
            return Tidying::Unfinished;
        }
        Tidying::No
    }

    /// A turn that tidies is about to begin in `chat`. Call it before the agent
    /// has the turn.
    pub(in crate::crew) fn begins_tidying(&self, chat: &str) {
        if let Some(hire) = self.own_chat_of(chat) {
            self.keep_tidying(|tidying| tidying.insert(hire));
        }
    }

    /// An answer to the person, or one that tidies, came to its end in `chat`.
    pub(in crate::crew) fn ends_tidying(&self, chat: &str) {
        if self.remembered.held.lock().saved.tidying.is_empty() {
            return;
        }
        if let Some(hire) = self.own_chat_of(chat) {
            self.keep_tidying(|tidying| tidying.remove(&hire));
        }
    }

    fn own_chat_of(&self, chat: &str) -> Option<Hire> {
        let member = self.member_working_in(chat)?;
        let is_own = self.place_of(chat)?.is_personal();
        is_own.then_some((member.id, member.created_at))
    }

    /// `change` answers whether it changed anything.
    fn keep_tidying(&self, change: impl FnOnce(&mut BTreeSet<Hire>) -> bool) {
        let _writer = self.writer.lock();
        let is_new = change(&mut self.remembered.held.lock().saved.tidying);
        if is_new && self.writable().is_ok() {
            self.remembered.save();
        }
    }
}
