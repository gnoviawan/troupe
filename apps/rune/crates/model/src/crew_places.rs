//! What each chat of the crew is for. A teammate has their own chat with the user, and one more
//! for every group they work in. The Crew view names them all: a member's `chats`, and
//! `retainedChats` for those of somebody who left. An older host names only a member's own chat.
//!
//! Notices, counts and links ask here whose a chat is and where it is read.

use serde_json::Value;
use troupe_protocol::ws::{CrewMemberChat, CrewPlace, CrewRetainedChat};

use crate::crew::{CrewMemberView, State};
use crate::crew_activity::PAST;

/// What one chat is for. It never changes for a chat, but for a teammate's own one: another takes its
/// place when they go on with another AI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// The teammate's own chat with the user.
    Personal,
    /// Their own chat from before they went on with another AI. It is only to be read.
    Earlier,
    /// Their work in this group. The group can be deleted since.
    Group(&'a str),
    /// What other teammates hand to them outside a group.
    Teammates,
    /// What they look for by themselves.
    Initiative,
}

impl<'a> Place<'a> {
    fn of(place: &'a CrewPlace) -> Self {
        match place {
            CrewPlace::Personal => Self::Personal,
            CrewPlace::Group { id } => Self::Group(id),
            CrewPlace::Teammates => Self::Teammates,
            CrewPlace::Initiative => Self::Initiative,
        }
    }

    #[must_use]
    pub fn group(self) -> Option<&'a str> {
        match self {
            Self::Group(id) => Some(id),
            _ => None,
        }
    }
}

/// One chat of the crew, and whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat<'a> {
    pub chat: &'a str,
    /// None once they left the crew.
    pub member: Option<&'a CrewMemberView>,
    /// Their name, also after they left. None when the host did not keep it.
    pub name: Option<&'a str>,
    pub place: Place<'a>,
    /// It takes no new turn. One that began before goes on, and can still ask.
    pub ended: bool,
    /// The person began a new topic after it. The talk goes on under that line.
    pub new_topic: bool,
}

impl Seat<'_> {
    /// Whether this is a chat the user writes in. The host refuses their words in any other.
    #[must_use]
    pub fn is_personal(&self) -> bool {
        self.place == Place::Personal
    }

    /// Whether it is in the crew's hands. The own chat of somebody who left is a quick chat now.
    #[must_use]
    pub fn on_crew(&self) -> bool {
        self.member.is_some() || !self.is_personal()
    }
}

/// The chats a member's `chats` names, without those for a place this client does not know.
fn listed(member: &CrewMemberView) -> impl Iterator<Item = CrewMemberChat> + '_ {
    let rows = member
        .rest
        .get("chats")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    rows.filter_map(|row| serde_json::from_value(row.clone()).ok())
}

/// `chats` and `retainedChats` as the host sent them, read once per view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seats {
    /// By member id.
    placed: Vec<(String, CrewMemberChat)>,
    /// With who they were, as far as the host kept it.
    left: Vec<(CrewRetainedChat, CrewMemberView)>,
}

/// Somebody who left the crew, for what the app still shows of them: a name and a face.
fn past(chat: &CrewRetainedChat) -> CrewMemberView {
    let name = chat.name.clone().filter(|name| !name.trim().is_empty());
    CrewMemberView {
        id: chat.member_id.clone(),
        name: name.unwrap_or_else(|| PAST.to_owned()),
        job: String::new(),
        paused: false,
        chat_id: None,
        rest: [("avatar", &chat.avatar), ("picture", &chat.picture)]
            .into_iter()
            .filter_map(|(field, kept)| Some((field.to_owned(), Value::from(kept.clone()?))))
            .collect(),
    }
}

impl Seats {
    pub(crate) fn read(members: &[CrewMemberView], retained: Option<&Value>) -> Self {
        let placed = members
            .iter()
            .flat_map(|m| listed(m).map(|chat| (m.id.clone(), chat)))
            .collect();
        let left = retained.and_then(Value::as_array).into_iter().flatten();
        Self {
            placed,
            left: left
                .filter_map(|row| serde_json::from_value(row.clone()).ok())
                .map(|chat| {
                    let who = past(&chat);
                    (chat, who)
                })
                .collect(),
        }
    }
}

impl State {
    /// Every chat of the crew that this client knows, each once: a member's own chat first, then
    /// what the host lists, then the chats of those who left.
    pub fn seats(&self) -> impl Iterator<Item = Seat<'_>> {
        let own = self.members.iter().filter_map(|m| {
            let chat = m.chat_id.as_deref()?;
            Some(Seat {
                chat,
                member: Some(m),
                name: Some(&m.name),
                place: Place::Personal,
                ended: false,
                new_topic: false,
            })
        });
        let placed = self.seats.placed.iter().filter_map(move |(id, chat)| {
            let m = self.members.iter().find(|m| m.id == *id)?;
            (m.chat_id.as_ref() != Some(&chat.chat_id)).then(|| Seat {
                chat: &chat.chat_id,
                member: Some(m),
                name: Some(&m.name),
                place: match Place::of(&chat.place) {
                    Place::Personal if chat.ended => Place::Earlier,
                    place => place,
                },
                ended: chat.ended,
                new_topic: chat.ended && chat.new_topic,
            })
        });
        // The same id can be hired again; that is somebody else.
        let left = self.seats.left.iter().map(|(chat, _)| Seat {
            chat: &chat.chat_id,
            member: None,
            name: chat.name.as_deref().filter(|name| !name.trim().is_empty()),
            place: chat.place.as_ref().map_or(Place::Personal, Place::of),
            ended: true,
            new_topic: false,
        });
        own.chain(placed).chain(left)
    }

    /// Whose chat this is and what it is for. None for a chat that is not the crew's.
    #[must_use]
    pub fn seat(&self, chat: &str) -> Option<Seat<'_>> {
        self.seats().find(|seat| seat.chat == chat)
    }

    /// Whether this is a teammate's own chat of now, and the talk in it is long enough that answers
    /// can get slower.
    #[must_use]
    pub fn is_long_talk(&self, chat: &str) -> bool {
        self.seats.placed.iter().any(|(_, row)| row.chat_id == chat && row.is_long && !row.ended)
    }

    /// Who worked in this chat and left the crew since. None for the own chat of somebody who left,
    /// which is a quick chat now.
    #[must_use]
    pub fn past_member(&self, chat: &str) -> Option<&CrewMemberView> {
        self.seat(chat).filter(|seat| seat.member.is_none() && !seat.is_personal())?;
        let mut left = self.seats.left.iter();
        left.find(|(kept, _)| kept.chat_id == chat).map(|(_, who)| who)
    }

    /// Every chat of one member on the crew, their own first.
    pub fn chats_of<'a>(&'a self, member: &'a str) -> impl Iterator<Item = Seat<'a>> {
        self.seats()
            .filter(move |seat| seat.member.is_some_and(|m| m.id == member))
    }

    /// The chats one member has for one place: the one in use, and older ones that can still ask.
    pub fn chats_at<'a>(&'a self, member: &'a str, place: &'a CrewPlace) -> impl Iterator<Item = &'a str> {
        let at = Place::of(place);
        self.chats_of(member).filter(move |seat| seat.place == at).map(|seat| seat.chat)
    }

    /// Every chat of a group, also of those who left it.
    pub fn chats_in<'a>(&'a self, group: &'a str) -> impl Iterator<Item = Seat<'a>> {
        self.seats()
            .filter(move |seat| seat.place == Place::Group(group))
    }

    /// Whether this is the chat in which the user talks with a teammate.
    #[must_use]
    pub fn is_own_talk(&self, chat: &str) -> bool {
        self.seat(chat).is_some_and(|seat| seat.member.is_some() && seat.is_personal())
    }

    /// Whether the user only reads this chat: it is the crew's, and not a teammate's own.
    #[must_use]
    pub fn only_to_read(&self, chat: &str) -> bool {
        self.seat(chat).is_some_and(|seat| !seat.is_personal())
    }
}

#[cfg(test)]
#[path = "crew_places_tests.rs"]
mod tests;
