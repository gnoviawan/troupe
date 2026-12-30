//! What a teammate's answer becomes for the person on their phone, whether it
//! was said in the teammate's own chat or in a group.

use super::super::files_out::Files;
use super::super::routing::{is_gone, name_of, To};
use super::super::store::{ReadUpTo, Say};
use super::super::text::Answer;
use super::super::{installed, now, words, MessageRef};
use super::{at_limit, name, say};
use crate::crew::made::TurnsOf;
use crate::crew::rooms::{InGroup, RoomsEngine, Said, WhyNot};
use crate::crew::{CrewState, MemberId};

/// A turn that the person began from there, and their message in it.
pub(super) struct Asked<'a> {
    pub turn_id: &'a str,
    pub to: &'a To,
    pub message: Option<&'a MessageRef>,
}

/// What `said` becomes for the phone, when the turn is one of a teammate's own
/// chat.
pub(super) fn from_own_chat(rooms: &RoomsEngine, asked: &Asked<'_>, said: &Said) -> Vec<Say> {
    let To::Member(member) = asked.to else {
        return Vec::new();
    };
    let one = One {
        id: &said.turn,
        said_in: &said.said_in,
        member,
        group: None,
        text: said.text.as_deref(),
        read: said.read.clone(),
    };
    one.says(rooms, asked)
}

/// What a teammate said in its own chat after the turn `asked_in` from the phone
/// was over: a sub-agent reported, or the limit of its AI passed. Nothing when
/// it said nothing and made nothing, since the answer is there already.
pub(crate) fn said_later(rooms: &RoomsEngine, asked_in: &str, mut said: Said) {
    let Some(messenger) = installed() else {
        return;
    };
    let Ok(store) = messenger.store() else {
        return;
    };
    let told = store.asked_in(asked_in).and_then(|asked| {
        // The connection was ended since.
        let Some((to, message)) = asked else {
            return Ok(false);
        };
        // A turn that ran into its limit said nothing, and may have made some.
        if !store.was_posted(&format!("answer:{asked_in}"))? {
            said.said_in.turns.push(asked_in.to_string());
        }
        let made = Files::of(&rooms.crew_store().made, &said.said_in);
        let has_made = made.is_some_and(|files| !files.under.is_nothing());
        if said.text.is_none() && !has_made {
            return Ok(false);
        }
        let asked = Asked {
            turn_id: asked_in,
            to: &To::of_key(&to),
            message: message.as_ref(),
        };
        store.post_all(&from_own_chat(rooms, &asked, &said), now())
    });
    if let Err(error) = told {
        log::error!("[crew-messenger] an answer was not kept: {error:?}");
    }
}

/// What a group said to a message, now that nobody works on it any more: the
/// answer of each one it was for, and why one has none.
pub(super) fn from_group(
    rooms: &RoomsEngine,
    crew: &CrewState,
    asked: &Asked<'_>,
    found: &InGroup,
    at: i64,
) -> Vec<Say> {
    let mut says = said_in_group(rooms, asked, found);
    for failed in &found.failed {
        let whom = one_of(asked.to, &failed.member);
        let who = name_of(&failed.member, crew).unwrap_or_else(|| A_TEAMMATE.to_string());
        let group = name(asked.to, crew);
        let words = match failed.why {
            WhyNot::HostStopped => words::was_cut_off(&who),
            WhyNot::StillWorks => words::still_works(&who),
            WhyNot::CannotAsk => words::cannot_ask(&who),
            WhyNot::WaitedTooLong => words::gave_up(Some(&who), 1),
            WhyNot::Gone => match is_gone(&whom, crew) {
                Some(nobody) => words::nobody(&nobody),
                None => words::did_not_work_in(&group),
            },
            WhyNot::AtLimit(Some(until)) => {
                says.push(at_limit(&whom, &who, until, at));
                continue;
            }
            WhyNot::AtLimit(None) => words::reached_limit(&who),
            WhyNot::InCircles(times) => words::went_in_circles(&who, times),
            WhyNot::Other => words::did_not_work_in(&group),
        };
        let id = format!("end:{}", failed.turn);
        says.push(say(id, &words, Some(&whom), asked.message));
    }
    says
}

/// Only the answers of it, also those that came after it was over.
pub(super) fn said_in_group(rooms: &RoomsEngine, asked: &Asked<'_>, found: &InGroup) -> Vec<Say> {
    let To::Group { id: group, .. } = asked.to else {
        return Vec::new();
    };
    let all = found.said.iter().chain(&found.said_later);
    let says = all.flat_map(|said| {
        let one = One {
            id: &said.turn,
            said_in: &said.said_in,
            member: &said.member,
            group: Some(group.as_str()),
            text: said.text.as_deref(),
            read: said.read.clone(),
        };
        one.says(rooms, asked)
    });
    says.collect()
}

const A_TEAMMATE: &str = "A teammate";

/// `to`, with only `member` of the group when it is one.
fn one_of(to: &To, member: &str) -> To {
    match to {
        To::Member(_) => To::Member(member.to_string()),
        To::Group { id, .. } => To::Group {
            id: id.clone(),
            members: vec![member.to_string()],
        },
    }
}

/// One answer.
struct One<'a> {
    id: &'a str,
    said_in: &'a TurnsOf,
    member: &'a str,
    group: Option<&'a str>,
    text: Option<&'a str>,
    read: Option<ReadUpTo>,
}

impl One<'_> {
    fn says(self, rooms: &RoomsEngine, asked: &Asked<'_>) -> Vec<Say> {
        let crew = rooms.crew_now();
        let who = name_of(self.member, &crew).unwrap_or_else(|| A_TEAMMATE.to_string());
        let group = self.group.and_then(|id| crew.group(id));
        let homes = rooms.crew_store().homes();
        let home = MemberId::parse(self.member)
            .ok()
            .and_then(|member| homes.checked_home(&member).ok());
        let answer = Answer {
            id: self.id,
            who: &who,
            group: group.map(|group| group.name.as_str()),
            to: &one_of(asked.to, self.member),
            turn_id: asked.turn_id,
            answers: asked.message.cloned(),
            text: self.text,
            read: self.read,
            home,
            made: &rooms.crew_store().made,
            said_in: self.said_in.clone(),
        };
        answer.says(&crew)
    }
}
