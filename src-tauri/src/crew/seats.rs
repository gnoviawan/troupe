//! Whose chat a chat is. Every reader asks here: the permission gate, the ask
//! rules, admission, the chat lists, unread and push. Nobody else looks at a
//! member's `chatId`.
//!
//! The index answers for every chat of the record: a personal one, one for a
//! place, one that takes no new turn, one that is being deleted and one of a
//! member who was let go. A chat that is just being opened is in it before
//! anything is asked of its agent. So a chat that can still act is always
//! known as a member's.

use std::collections::{HashMap, HashSet};

use super::model::{CrewMember, CrewState, MemberId};
use super::place::Place;
use super::rooms::AsksFor;
use super::store::CrewStore;
use crate::acp::orchestrator::SubagentApprovals;

/// Who has the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Holder {
    /// A member on the crew, by its hire (`createdAt`).
    Hired { hire: u64 },
    /// A member who was let go, with the name of its parked folder.
    LetGo { home: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stand {
    /// It takes turns.
    Open,
    /// It takes no new turn. One that began before may still run.
    Ended,
    /// The same, and it is to be deleted.
    Gone,
}

/// What one chat is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Seat {
    pub(super) member: MemberId,
    pub(super) place: Place,
    pub(super) holder: Holder,
    pub(super) stand: Stand,
}

/// The chats of the record, by chat id. Made again each time the record is
/// stored, so a turn looks one chat up instead of scanning the members.
#[derive(Debug, Default)]
pub(super) struct ChatIndex {
    seats: HashMap<String, Seat>,
    /// The chats that were opened and are not in the record yet.
    opening: HashMap<String, Seat>,
    paused: HashSet<MemberId>,
    pub(super) paused_until: Option<u64>,
}

impl ChatIndex {
    pub(super) fn of(state: &CrewState) -> Self {
        let mut index = Self::default();
        index.follow(state);
        index
    }

    /// Say what `state` says from here on. The chats that are being opened
    /// stay.
    pub(super) fn follow(&mut self, state: &CrewState) {
        let kept = state.retained_chats.iter().filter_map(|kept| {
            let stand = match (kept.gone, kept.place.is_personal()) {
                (true, _) => Stand::Gone,
                // It goes on as a quick chat.
                (false, true) => Stand::Open,
                (false, false) => Stand::Ended,
            };
            let seat = Seat {
                member: MemberId::parse(&kept.member_id).ok()?,
                place: kept.place.clone(),
                holder: Holder::LetGo {
                    home: kept.home.clone(),
                },
                stand,
            };
            Some((kept.chat_id.clone(), seat))
        });
        let placed = state.place_chats.iter().filter_map(|chat| {
            let is_hired = state
                .member(&chat.member_id)
                .is_some_and(|member| member.created_at == chat.hire);
            let stand = match (chat.gone, chat.is_open() && is_hired) {
                (true, _) => Stand::Gone,
                (false, true) => Stand::Open,
                (false, false) => Stand::Ended,
            };
            let holder = if is_hired {
                Holder::Hired { hire: chat.hire }
            } else {
                Holder::LetGo { home: None }
            };
            let seat = Seat {
                member: MemberId::parse(&chat.member_id).ok()?,
                place: chat.place.clone(),
                holder,
                stand,
            };
            Some((chat.chat_id.clone(), seat))
        });
        let personal = state.members.iter().filter_map(|member| {
            let seat = Seat {
                member: MemberId::parse(&member.id).ok()?,
                place: Place::Personal,
                holder: Holder::Hired {
                    hire: member.created_at,
                },
                stand: Stand::Open,
            };
            Some((member.chat_id.clone()?, seat))
        });
        self.seats = kept.chain(placed).chain(personal).collect();
        self.paused = state
            .members
            .iter()
            .filter(|member| member.paused)
            .filter_map(|member| MemberId::parse(&member.id).ok())
            .collect();
        self.paused_until = state.paused_until;
    }

    pub(super) fn seat(&self, chat: &str) -> Option<&Seat> {
        self.seats.get(chat).or_else(|| self.opening.get(chat))
    }

    /// The chats that are over, but kept. A personal chat is one of them once
    /// another AI has taken its place.
    fn ended(&self) -> HashSet<String> {
        let ended = self
            .seats
            .iter()
            .filter(|(_, seat)| seat.stand == Stand::Ended);
        ended.map(|(chat, _)| chat.clone()).collect()
    }

    pub(super) fn is_paused(&self, member: &MemberId) -> bool {
        self.paused.contains(member)
    }
}

/// Holds the place of a chat in the index from when it was opened until the
/// record has it, or it was deleted because the record did not take it.
pub(super) struct OpeningSeat<'a> {
    store: &'a CrewStore,
    chat: String,
}

impl Drop for OpeningSeat<'_> {
    fn drop(&mut self) {
        self.store.chat_index().opening.remove(&self.chat);
    }
}

impl CrewStore {
    pub(super) fn seat(&self, chat: &str) -> Option<Seat> {
        self.chat_index().seat(chat).cloned()
    }

    /// Know `chat` as the one `member`, hired at `hire`, gets for `place`,
    /// until the answer is dropped. Call it before anything is asked of the
    /// chat's agent.
    pub(super) fn seat_opening(
        &self,
        chat: &str,
        member: &MemberId,
        hire: u64,
        place: &Place,
    ) -> OpeningSeat<'_> {
        let seat = Seat {
            member: member.clone(),
            place: place.clone(),
            holder: Holder::Hired { hire },
            stand: Stand::Open,
        };
        self.chat_index().opening.insert(chat.to_string(), seat);
        OpeningSeat {
            store: self,
            chat: chat.to_string(),
        }
    }

    /// The member whose chat `chat` is or was, whatever it is for and also
    /// after the member was let go. Another member may have the id by now:
    /// what the crew lets a member do goes by [`Self::member_working_in`].
    #[must_use]
    pub fn member_of_chat(&self, chat: &str) -> Option<MemberId> {
        self.chat_index().seat(chat).map(|seat| seat.member.clone())
    }

    /// Whether `chat` was a member's and takes no new turn any more.
    #[must_use]
    pub(super) fn is_over(&self, chat: &str) -> bool {
        self.seat(chat)
            .is_some_and(|seat| seat.stand != Stand::Open)
    }

    /// What `chat` is for; `None` when it is no member's.
    #[must_use]
    pub fn place_of(&self, chat: &str) -> Option<Place> {
        self.chat_index().seat(chat).map(|seat| seat.place.clone())
    }

    /// The member on the crew whose chat `chat` is; `None` once the hire that
    /// had it is over.
    #[must_use]
    pub fn member_working_in(&self, chat: &str) -> Option<CrewMember> {
        let seat = self.seat(chat)?;
        let Holder::Hired { hire } = seat.holder else {
            return None;
        };
        let state = self.state.lock();
        let member = state.member(seat.member.as_str())?;
        (member.created_at == hire).then(|| member.clone())
    }

    /// Whether whoever had `chat` was let go. A personal chat goes on as a quick
    /// chat then.
    pub(super) fn was_let_go(&self, chat: &str) -> bool {
        self.seat(chat)
            .is_some_and(|seat| matches!(seat.holder, Holder::LetGo { .. }))
    }

    /// Whose chat `chat` is and what for, also one that takes no new turn any
    /// more; `None` once the hire that had it is over.
    pub(super) fn member_and_place(&self, chat: &str) -> Option<(MemberId, Place)> {
        let seat = self.seat(chat)?;
        matches!(seat.holder, Holder::Hired { .. }).then_some((seat.member, seat.place))
    }

    /// Whether a turn for `member` may begin in `chat`: it is the member's,
    /// who is on the crew, and it takes new turns.
    pub(super) fn takes_turns_of(&self, chat: &str, member: &MemberId) -> bool {
        self.seat(chat).is_some_and(|seat| {
            seat.member == *member
                && seat.stand == Stand::Open
                && matches!(seat.holder, Holder::Hired { .. })
        })
    }

    /// Whether `chat` is for a group that has its members ask before they
    /// act, or for what the member begins by itself. One that is being
    /// deleted, or whose group is not there, asks too.
    #[must_use]
    pub fn asks_for_its_place(&self, chat: &str) -> bool {
        self.place_asks_for(chat).is_some()
    }

    /// Whether `chat` is for what the member begins by itself: nobody asked for
    /// anything that is done there.
    #[must_use]
    pub fn is_for_own_ideas(&self, chat: &str) -> bool {
        self.place_of(chat) == Some(Place::Initiative)
    }

    /// Whether `chat` is for what teammates hand over. Who has the member ask
    /// there goes by the turn (`rooms::turn_asks_for`). Before the first one,
    /// and whenever the host does not know which it is, the work may be that of
    /// a teammate who asks first.
    #[must_use]
    pub fn asks_without_a_turn(&self, chat: &str) -> bool {
        self.place_of(chat) == Some(Place::Teammates)
    }

    /// Who has the member ask in `chat` because of what the chat is for,
    /// whatever turn runs there.
    pub(super) fn place_asks_for(&self, chat: &str) -> Option<AsksFor> {
        let seat = self.seat(chat)?;
        if seat.place == Place::Initiative {
            return Some(AsksFor::Alone);
        }
        let group = seat.place.group()?;
        let state = self.state.lock();
        let Some(group) = state.group(group).filter(|_| seat.stand != Stand::Gone) else {
            return Some(AsksFor::Unknown);
        };
        let asks = group.approvals != SubagentApprovals::AllowAll;
        asks.then(|| AsksFor::Group(group.name.clone()))
    }

    /// Who works in `chat` and where, as in "Raka in Shop team" or "Raka for
    /// teammates"; `None` for a chat that is personal or no member's.
    #[must_use]
    pub fn place_title(&self, chat: &str) -> Option<String> {
        let seat = self.seat(chat).filter(|seat| !seat.place.is_personal())?;
        let state = self.state.lock();
        let name = match &seat.holder {
            Holder::Hired { .. } => state
                .member(seat.member.as_str())
                .map(|member| member.name.clone()),
            Holder::LetGo { .. } => state
                .retained_chats
                .iter()
                .find(|kept| kept.chat_id == chat)
                .and_then(|kept| kept.name.clone()),
        };
        let name = name.unwrap_or_else(|| seat.member.to_string());
        let group = seat.place.group().filter(|_| seat.stand != Stand::Gone);
        Some(match group.and_then(|id| state.group(id)) {
            Some(group) => format!("{name} in {}", group.name),
            None => match seat.place {
                Place::Teammates => format!("{name} for teammates"),
                Place::Initiative => format!("{name} on ideas"),
                Place::Group { .. } | Place::Personal => name,
            },
        })
    }
}

/// Whether `chat` is a member's chat that is not its personal one, on the
/// crew or let go. No chat list shows it, it is never unread, and only the
/// host deletes it.
#[must_use]
pub fn is_place_chat(chat: &str) -> bool {
    super::installed()
        .and_then(|store| store.place_of(chat))
        .is_some_and(|place| !place.is_personal())
}

/// [`CrewStore::place_title`] on this host.
#[must_use]
pub fn place_title(chat: &str) -> Option<String> {
    super::installed()?.place_title(chat)
}

/// The chats of `state` that a member no longer works in: it left the group, was
/// let go, or has a newer chat for the same place. They stay to be read.
pub(super) fn ended_chats(state: &CrewState) -> HashSet<String> {
    ChatIndex::of(state).ended()
}

/// [`CrewStore::is_over`] on this host.
#[must_use]
pub(crate) fn is_over(chat: &str) -> bool {
    super::installed().is_some_and(|store| store.is_over(chat))
}

/// What a member's agent is told when it wants to read a chat of the crew.
pub const NOT_YOURS_TO_READ: &str =
    "That chat is a Troupe Crew member's, so you cannot read it here. Look up your own earlier \
     work with crew_look_back.";

impl CrewStore {
    /// Whether what works for `reader` may read `chat`. An agent of the crew
    /// reads no other chat of the crew, not even another one of the same member:
    /// `crew_look_back` has the rules for that.
    #[must_use]
    pub fn may_read(&self, reader: &str, chat: &str) -> bool {
        reader == chat
            || self.member_of_chat(reader).is_none()
            || self.member_of_chat(chat).is_none()
    }
}

/// [`CrewStore::may_read`] on this host.
#[must_use]
pub fn may_read(reader: &str, chat: &str) -> bool {
    super::installed().is_none_or(|store| store.may_read(reader, chat))
}

/// The code of a refused try to do in a member's chat that is not its personal
/// one what only the host may do.
pub const NOT_THE_PERSONAL_CHAT: &str = "not_the_personal_chat";
/// What it says to a try to write there. The places where a person's words come
/// in ask [`is_place_chat`]; admission does not, because a group's message and
/// an edited draft are a person's words too.
pub const ONLY_THE_HOST_WRITES: &str =
    "A crew member works for others here. Write in the group or in the member's own chat.";
/// What it says to a try to delete it.
pub const ONLY_THE_HOST_DELETES: &str =
    "Troupe keeps this chat for a crew member, so it cannot be deleted here.";

#[cfg(test)]
#[path = "seats_tests.rs"]
mod seats_tests;
