//! Words that the user wrote on their phone count as unseen until a person
//! looked at them in Troupe. While a member has worked on unseen ones, it asks
//! first in every turn that begins, whatever it is set to: whoever has the phone
//! and not the computer could have left an order there for later work.
//!
//! What a turn has to do is settled as it begins ([`turn_begins`]), and nothing
//! changes under it. Which words are unseen is in the store
//! (`store/unseen.rs`). For whom the turn works stays as it is.

use std::sync::Arc;

use troupe_crew_words::talks::{Talk, UnseenTalk};

use super::in_chat::{before_edit, work_for, WorkFor};
use super::{RoomError, RoomsEngine};
use crate::crew::from_phone::is_from_phone;
use crate::crew::rooms::model::{turn_of_chat_turn, Turn};
use crate::crew::rooms::store::Noted;
use crate::crew::rooms::{did_not_open, installed};
use crate::crew::CrewState;
use crate::web::prompt_turn::TurnOrigin;

/// Why the work of a turn asks first: the talk with the unseen words, `None`
/// when the host cannot read which ones there are.
pub type Unseen = Option<Talk>;

/// Settles whether the turn `turn`, about to begin in `chat`, asks first
/// because of unseen words. Before anybody asks how `chat` has to work in it.
pub(crate) fn turn_begins(chat: &str, turn: Option<&str>, origin: TurnOrigin) {
    if let Some(rooms) = installed() {
        rooms.turn_begins(chat, turn, origin);
    }
}

/// The unseen words that have the work ask first which the chat turn `turn`
/// began.
pub(crate) fn unseen_in(turn: &str) -> Option<Unseen> {
    let Some(rooms) = installed() else {
        return did_not_open().then_some(None);
    };
    let of = before_edit(turn.to_string());
    let unseen = rooms.unseen.lock().get(&of).cloned();
    unseen
}

/// [`unseen_in`] for a turn without an id in the member's chat `chat`.
pub(crate) fn unseen_without_a_turn(chat: &str) -> Option<Unseen> {
    unseen_in(&nameless(chat))
}

/// Whether somebody may not have seen all that was written on the phone. A chat
/// that opens then may need to ask from its first turn on.
pub(crate) fn may_be_unseen() -> bool {
    installed().map_or_else(did_not_open, |rooms| {
        rooms.store.unseen().map_or(true, |talks| !talks.is_empty())
    })
}

/// Stands for the turn without an id in `chat`.
fn nameless(chat: &str) -> String {
    format!("in {chat}")
}

/// What the member of a turn that is about to begin has to do with unseen words
/// from here on. It is saved before the agent gets the turn. Dropped without
/// [`Self::began`], the turn never was one.
pub(crate) struct Starting {
    rooms: Arc<RoomsEngine>,
    member: String,
    noted: Option<Noted>,
}

impl Starting {
    /// Nothing for a chat that is no member's. The error says that the turn may
    /// not begin: nobody would know of its words later.
    pub(crate) fn of(chat: &str, turn: Option<&str>) -> Result<Option<Self>, String> {
        let Some((rooms, turn)) = installed().zip(turn) else {
            return Ok(None);
        };
        let Some((member, place)) = rooms.crew.member_and_place(chat) else {
            return Ok(None);
        };
        let member = member.to_string();
        let written_in = is_from_phone(turn).then(|| Talk::Member(member.clone()));
        if written_in.is_some() && !place.is_personal() {
            log::warn!("[crew-rooms] a turn from the phone is not in the member's own chat");
        }
        let noted = rooms.turn_in_store(Some(turn)).and_then(|row| {
            // Nothing new can come with any other.
            if row.is_none() && written_in.is_none() {
                return Ok(None);
            }
            let store = &rooms.store;
            let noted = store.note_unseen(&member, row.as_ref(), written_in.as_ref());
            noted.map(Some)
        });
        let noted = noted.map_err(|error| {
            log::warn!("[crew-rooms] a turn does not begin, its words cannot be noted: {error}");
            "Troupe could not save where this came from".to_string()
        })?;
        Ok(noted.map(|noted| Self {
            rooms: Arc::clone(&rooms),
            member,
            noted: Some(noted),
        }))
    }

    /// The agent has the turn, and what was written stands in the chat.
    pub(crate) fn began(mut self) {
        let Some(noted) = self.noted.take() else {
            return;
        };
        match self.rooms.store.unseen_stands(&self.member, &noted) {
            Ok(true) => self.rooms.groups_changed(),
            Ok(false) => {}
            Err(error) => log::warn!("[crew-rooms] unseen words keep their old place: {error}"),
        }
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        let Some(noted) = self.noted.take() else {
            return;
        };
        if let Err(error) = self.rooms.store.take_back_unseen(&self.member, &noted) {
            log::warn!("[crew-rooms] a turn that never began left a note: {error}");
        }
    }
}

impl RoomsEngine {
    fn turn_begins(&self, chat: &str, turn: Option<&str>, origin: TurnOrigin) {
        let Some((member, _)) = self.crew.member_and_place(chat) else {
            return;
        };
        let began = turn.map(|turn| self.sink.will_work_for(chat, turn, origin));
        let began = began.map_or_else(|| nameless(chat), before_edit);
        let crew = Some(self.crew.as_ref());
        // It asks as it is. A later turn of the same work does so too.
        let is_from_there = matches!(work_for(Some(self), crew, &began), WorkFor::Phone(_));
        let talks = self
            .turn_in_store(turn)
            .and_then(|row| self.store.unseen_by(member.as_str(), row.as_ref()));
        let unseen = match talks {
            _ if is_from_there => None,
            Ok(talks) => talks.into_iter().next().map(Some),
            Err(error) => {
                log::warn!("[crew-rooms] unseen words cannot be read; a turn asks: {error}");
                Some(None)
            }
        };
        let mut all = self.unseen.lock();
        match unseen {
            Some(unseen) => {
                log::info!("[crew-rooms] a turn of {member} asks first: unseen words");
                all.insert(began, unseen);
            }
            None => {
                all.remove(&began);
            }
        }
    }

    /// The row of the chat turn `turn`, for one that this engine started.
    fn turn_in_store(&self, turn: Option<&str>) -> rusqlite::Result<Option<Turn>> {
        let id = turn.and_then(turn_of_chat_turn);
        id.map_or(Ok(None), |id| self.store.turn(id))
    }

    /// A person looked at a talk in Troupe, on a device that may approve.
    /// Answers whether they have seen all that was written on the phone there.
    pub fn talk_seen(&self, at: &UnseenTalk) -> Result<bool, RoomError> {
        let has_seen = self.store.talk_seen(at)?;
        if has_seen {
            log::info!("[crew-rooms] what was written on the phone was looked at");
            self.groups_changed();
        }
        Ok(has_seen)
    }

    /// Nobody can look at the chat of a member who was let go. Answers whether
    /// nothing of such a one is left.
    pub(super) fn forget_unseen(&self, crew: &CrewState) -> bool {
        match self.store.forget_unseen_of(|id| crew.member(id).is_some()) {
            Ok(true) => self.groups_changed(),
            Ok(false) => {}
            Err(error) => {
                log::warn!("[crew-rooms] unseen words of a let-go member are left: {error}");
                return false;
            }
        }
        true
    }
}
