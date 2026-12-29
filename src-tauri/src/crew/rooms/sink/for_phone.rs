//! What the members say in their own chats after the turn that the messenger on
//! the phone waited for: a sub-agent reported, the limit of the AI passed, the
//! agent went on by itself, or a person had another AI answer. The engine finds
//! out what of it is for the phone (`rooms/engine/for_phone.rs`).

use super::{Chats, How, RoomsSink, Work};
use crate::crew::follow_up::request_of;
use crate::crew::from_phone::is_from_phone;

/// A turn that ended well, and may have an answer for the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::crew::rooms) struct SaidLater {
    pub(in crate::crew::rooms) chat: String,
    pub(in crate::crew::rooms) turn: String,
    /// The first turn of the same work, which may be a round of a job.
    pub(in crate::crew::rooms) root: String,
    pub(in crate::crew::rooms) of: Later,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::crew::rooms) enum Later {
    /// It goes on with this turn, which may be from the phone.
    GoesOn(String),
    /// The agent went on by itself behind this turn, which is `turn` or an
    /// earlier one of the same work. Its words are in `turn`.
    Alone(String),
    /// A person began it in Troupe, as the first in its chat. Only the first can
    /// be what another AI did not get to, and to find that out takes long: both
    /// chats are read whole.
    ByPerson,
}

/// Whether `turn` is from there, or about a request that a turn from there may
/// have made.
fn may_be_for_phone(turn: &str) -> bool {
    is_from_phone(turn) || request_of(turn).is_some()
}

impl SaidLater {
    pub(super) fn of(work: &Work, chat: &str, how: How) -> Option<Self> {
        if how != How::Done {
            return None;
        }
        // The one that waits for the turn from the phone has its answer.
        if is_from_phone(&work.turn) {
            return None;
        }
        let of = if work.by_person && work.is_first && work.turn == work.root {
            Later::ByPerson
        } else if may_be_for_phone(work.works_for()) {
            Later::GoesOn(work.works_for().to_string())
        } else {
            return None;
        };
        Some(Self {
            chat: chat.to_string(),
            turn: work.turn.clone(),
            root: work.root.clone(),
            of,
        })
    }
}

impl Chats {
    /// The agent of `chat`, which is no group's, stopped working without a turn.
    /// Whether that may be for the phone.
    pub(super) fn went_on_alone(&mut self, chat: &str) -> bool {
        let is_over = !self.running.contains_key(chat);
        let work = self.works.get(chat).filter(|work| !work.is_open());
        let work = work.filter(|work| is_over && may_be_for_phone(work.works_for()));
        let Some(work) = work else {
            return false;
        };
        self.later.push(SaidLater {
            chat: chat.to_string(),
            turn: work.turn.clone(),
            root: work.root.clone(),
            of: Later::Alone(work.works_for().to_string()),
        });
        true
    }
}

impl RoomsSink {
    pub(in crate::crew::rooms) fn take_said_later(&self) -> Vec<SaidLater> {
        std::mem::take(&mut self.chats.lock().later)
    }

    /// Whether the last turn of `chat` ended at the limit of its AI. A turn that
    /// begins there ends that.
    pub(in crate::crew::rooms) fn is_limited(&self, chat: &str) -> bool {
        self.chats.lock().limited.contains(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_that_a_person_types_in_a_chat_is_looked_up() {
        let mut typed = Work::begin("typed-1");
        typed.by_person = true;
        let of = |work: &Work| SaidLater::of(work, "chat", How::Done).map(|later| later.of);
        assert_eq!(of(&typed), None);
        typed.is_first = true;
        assert_eq!(of(&typed), Some(Later::ByPerson));
    }
}
