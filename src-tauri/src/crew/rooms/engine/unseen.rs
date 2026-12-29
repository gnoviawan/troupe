//! Words that the user wrote on their phone count as unseen until a person
//! looked at them in Troupe. While work knows of unseen ones it asks first,
//! whatever its member is set to: whoever has the phone and not the computer
//! could have left an order there for later work.
//!
//! What the work was told is noted as each turn of it begins ([`turn_begins`]),
//! and when more comes in the middle of it ([`RoomsEngine::answered_in_words`]).
//! Whether any of that is still unseen is asked anew each time, so a look has
//! work that runs go on without asking. Which words are unseen is in the store
//! (`store/unseen.rs`). For whom the turn works stays as it is.

use std::sync::Arc;

use troupe_crew_words::talks::{Talk, UnseenTalk};

use super::in_chat::{before_edit, work_for, WorkFor};
use super::{RoomError, RoomsEngine};
use crate::crew::from_phone::is_from_phone;
use crate::crew::rooms::model::{turn_of_chat_turn, Turn};
use crate::crew::rooms::store::{Seen, Told, Written};
use crate::crew::rooms::{did_not_open, installed};
use crate::crew::CrewState;
use crate::web::prompt_turn::TurnOrigin;

/// Why work asks first: the talk with the unseen words, `None` when the host
/// cannot read which ones there are.
pub type Unseen = Option<Talk>;

/// What work was told of words from the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Knows {
    Words(Vec<Told>),
    /// The host could not read it. The work asks to its end.
    Lost,
}

/// Notes what the turn `turn`, about to begin in `chat`, is told of unseen
/// words. Before anybody asks how `chat` has to work in it.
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
    rooms.still_unseen(&before_edit(turn.to_string()))
}

/// [`unseen_in`] for a turn without an id in the member's chat `chat`, and for
/// all that `chat` does since words came in the middle of it.
pub(crate) fn unseen_without_a_turn(chat: &str) -> Option<Unseen> {
    unseen_in(&nameless(chat))
}

/// Whether somebody may not have seen all that was written on the phone. A chat
/// that opens then may need to ask from its first turn on.
pub(crate) fn may_be_unseen() -> bool {
    installed().map_or_else(did_not_open, |rooms| {
        let talks = rooms.store.unseen(|_, _| true);
        talks.map_or(true, |talks| !talks.is_empty())
    })
}

/// Stands for the turn without an id in `chat`.
fn nameless(chat: &str) -> String {
    format!("in {chat}")
}

/// A turn that is about to begin and what the user wrote on the phone for it,
/// which is saved before the agent gets it. Dropped without [`Self::began`], the
/// turn never was one.
pub(crate) struct Starting {
    rooms: Arc<RoomsEngine>,
    /// The `rev` of those words.
    wrote: Option<i64>,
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
        let written = is_from_phone(turn).then(|| Written {
            talk: Talk::Member(member.to_string()),
            chat: Some(chat.to_string()),
            message: format!("turn:{turn}"),
        });
        if written.is_some() && !place.is_personal() {
            log::warn!("[crew-rooms] a turn from the phone is not in the member's own chat");
        }
        let wrote = rooms.turn_in_store(Some(turn)).and_then(|row| {
            // Nothing new can come with any other.
            if row.is_none() && written.is_none() {
                return Ok(None);
            }
            let (member, row) = (member.as_str(), row.as_ref());
            rooms.store.note_unseen(member, row, written.as_ref())
        });
        let wrote = wrote.map_err(|error| {
            log::warn!("[crew-rooms] a turn does not begin, its words cannot be noted: {error}");
            "Troupe could not save where this came from".to_string()
        })?;
        Ok(wrote.is_some().then_some(Self { rooms, wrote }))
    }

    /// The agent has the turn, and what was written stands in the chat.
    pub(crate) fn began(mut self) {
        if self.wrote.take().is_some() {
            self.rooms.groups_changed();
        }
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        if let Some(rev) = self.wrote.take() {
            self.rooms.take_back_unseen(rev);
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
        let told = self
            .turn_in_store(turn)
            .and_then(|row| self.store.unseen_by(member.as_str(), row.as_ref()));
        let knows = match told {
            _ if is_from_there => None,
            Ok(told) => (!told.is_empty()).then_some(Knows::Words(told)),
            Err(error) => {
                log::warn!("[crew-rooms] unseen words cannot be read; a turn asks: {error}");
                Some(Knows::Lost)
            }
        };
        let mut all = self.unseen.lock();
        match knows {
            Some(knows) => {
                log::info!("[crew-rooms] a turn of {member} asks first: unseen words");
                all.insert(began, knows);
            }
            None => {
                all.remove(&began);
            }
        }
    }

    /// The unseen words that have the work ask first that the turn `began`
    /// began.
    fn still_unseen(&self, began: &str) -> Option<Unseen> {
        let knows = self.unseen.lock().get(began).cloned()?;
        let Knows::Words(told) = knows else {
            return Some(None);
        };
        match self.store.still_unseen(&told) {
            Ok(unseen) => unseen.into_iter().next().map(|(talk, _)| Some(talk)),
            Err(error) => {
                log::warn!("[crew-rooms] unseen words cannot be read; work asks: {error}");
                Some(None)
            }
        }
    }

    /// All that `chat` works on now is told `more` in the middle of it.
    fn hears(&self, chat: &str, more: &[Told]) {
        let mut turns = self.at_work_in(chat);
        turns.extend(self.sink.works_for(chat).map(before_edit));
        // A sub-agent may still work for an earlier turn.
        turns.push(nameless(chat));
        let mut all = self.unseen.lock();
        for turn in turns {
            let knows = all.entry(turn).or_insert_with(|| Knows::Words(Vec::new()));
            if let Knows::Words(told) = knows {
                told.extend_from_slice(more);
            }
        }
    }

    /// The user typed on their phone what answers a question in the own chat
    /// `chat` of `member`, and will stand there as `message`. Call it before the
    /// answer is given, and [`Self::take_back_unseen`] with the `rev` when it was
    /// not: whoever cannot save it may not give it.
    pub(crate) fn answered_in_words(
        &self,
        member: &str,
        chat: &str,
        message: String,
    ) -> Result<i64, RoomError> {
        let talk = Talk::Member(member.to_string());
        let written = Written {
            talk: talk.clone(),
            chat: Some(chat.to_string()),
            message,
        };
        let wrote = self.store.note_unseen(member, None, Some(&written))?;
        let rev = wrote.ok_or(RoomError::Unavailable)?;
        self.hears(chat, &[(talk, rev)]);
        Ok(rev)
    }

    /// The words that stand there as `message` are in the chat now.
    pub(crate) fn unseen_words_stand(&self) {
        self.groups_changed();
    }

    pub(crate) fn take_back_unseen(&self, rev: i64) {
        if let Err(error) = self.store.take_back_unseen(rev) {
            log::warn!("[crew-rooms] words that never came left a note: {error}");
        }
    }

    /// The member of `chat` reads what stands in its group by now, in the middle
    /// of a turn.
    pub(super) fn reads_the_group(&self, chat: &str) -> Result<(), RoomError> {
        let Some((member, place)) = self.crew.member_and_place(chat) else {
            return Ok(());
        };
        let turn = self.sink.works_for(chat);
        let row = self.turn_in_store(turn.as_deref())?;
        if place.group().is_none() || row.is_none() {
            return Ok(());
        }
        let told = self.store.unseen_by(member.as_str(), row.as_ref())?;
        if !told.is_empty() {
            self.store
                .note_unseen(member.as_str(), row.as_ref(), None)?;
            self.hears(chat, &told);
        }
        Ok(())
    }

    /// The row of the chat turn `turn`, for one that this engine started.
    fn turn_in_store(&self, turn: Option<&str>) -> rusqlite::Result<Option<Turn>> {
        let id = turn.and_then(turn_of_chat_turn);
        id.map_or(Ok(None), |id| self.store.turn(id))
    }

    /// A person looked at a talk in Troupe, on a device that may approve.
    /// Answers whether they have seen all that was written on the phone there.
    pub fn talk_seen(&self, at: &UnseenTalk) -> Result<bool, RoomError> {
        let seen = self.store.talk_seen(at)?;
        if seen == Seen::Nothing {
            return Ok(false);
        }
        log::info!("[crew-rooms] what was written on the phone was looked at");
        let is_left = |knows: &Knows| match knows {
            Knows::Words(told) => {
                let left = self.store.still_unseen(told);
                left.map_or(true, |left| !left.is_empty())
            }
            Knows::Lost => true,
        };
        self.unseen.lock().retain(|_, knows| is_left(knows));
        self.groups_changed();
        Ok(seen == Seen::All)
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
