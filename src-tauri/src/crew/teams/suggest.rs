//! A member suggests a team. What is wrong with it is told to the member, so that
//! it can correct it before the user sees anything.

use troupe_protocol::ws::{
    CrewTeamGroup, CrewTeamPerson, CrewTeamProposal, CrewTeamRefusal, CrewTeamRefused,
    CrewTeamSeat, CrewTeamState,
};

use super::check::{check, is_same_name, Most};
use super::{Kept, TeamError};
use crate::acp::host_mcp::crew_team::{TeamGroupInput, TeamInput, TeamPersonInput};
use crate::crew::model::{CrewError, CrewMember, CrewState, MAX_BRIEF_BYTES, MAX_NAME_CHARS};
use crate::crew::CrewStore;
use crate::logging::redact_session_id;

const MAX_PEOPLE: usize = 10;
/// Less than a person may write: somebody has to read it on the card.
const MAX_ROLE_BYTES: usize = 8_000;
const MAX_WHY_CHARS: usize = 240;
const MAX_APPS: usize = 5;

/// Why a member could not suggest a team. The message is for the member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotSuggested {
    pub code: &'static str,
    pub message: String,
}

fn no(code: &'static str, message: impl Into<String>) -> NotSuggested {
    NotSuggested {
        code,
        message: message.into(),
    }
}

fn invalid(message: impl Into<String>) -> NotSuggested {
    no("invalid_input", message)
}

impl From<CrewError> for NotSuggested {
    fn from(error: CrewError) -> Self {
        no(
            "unavailable",
            format!("nothing was suggested: {error}; tell the user"),
        )
    }
}

/// The card that the user has now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggested {
    pub proposal: CrewTeamProposal,
    /// The same team waited already.
    pub waited: bool,
}

impl CrewStore {
    /// The member that works in `chat` suggests `team`. One waits at a time: the
    /// same again is the one that waits, and another one takes its place.
    pub fn suggest_team(&self, chat: &str, team: TeamInput) -> Result<Suggested, NotSuggested> {
        let member = self.member_working_in(chat).ok_or_else(|| {
            no(
                "not_a_member_chat",
                "only a Troupe Crew member can suggest teammates",
            )
        })?;
        let from = self
            .works_from(chat)
            .ok_or_else(|| no("no_turn", "this turn is over, so nothing was suggested"))?;
        let place = from.place.clone().unwrap_or_default();
        if !place.is_personal() && place.group().is_none() {
            return Err(no(
                "wrong_chat",
                "the user does not read this chat, so no card can stand here; say in your reply \
                 which people are missing",
            ));
        }
        if !self.teams.were_shown() {
            return Err(no(
                "no_card",
                "no Troupe app that shows this card was connected yet; describe the people in \
                 your reply instead, and say that the user can hire them in Crew",
            ));
        }
        let _writer = self.writer.lock();
        self.writable()?;
        let crew = self.state();
        let mut proposal = read(&member, team, &crew)?;
        let people: Vec<(&str, &str)> = named(&proposal.people);
        check(&people, proposal.group.as_ref(), &crew, self.most())
            .map_err(|refused| told(&refused, &proposal, &crew))?;
        proposal.from = from;

        let suggested = self.teams.change(|file| {
            let mut own = file.teams.iter_mut();
            let own = own.find(|kept| {
                let state = kept.proposal.state;
                let waits = matches!(state, CrewTeamState::Open | CrewTeamState::Making);
                let is_no = state == CrewTeamState::Refused && !kept.asked_since;
                kept.is_of(&member.id, member.created_at) && (waits || is_no)
            });
            match own {
                Some(kept) if kept.proposal.state == CrewTeamState::Refused => {
                    return Err(no(
                        "said_no",
                        "the user said no to the last team; do not suggest another one before \
                         they write to you again and want one",
                    ));
                }
                Some(kept) if kept.proposal.state == CrewTeamState::Making => {
                    return Err(no(
                        "being_made",
                        "the last team you suggested is being made; finish your reply",
                    ));
                }
                Some(kept) if is_same_team(&kept.proposal, &proposal) => {
                    return Ok(Suggested {
                        proposal: kept.proposal.clone(),
                        waited: true,
                    });
                }
                Some(kept) => {
                    kept.close(CrewTeamState::Replaced);
                    kept.heard = true;
                }
                None => {}
            }
            file.teams.push(Kept {
                hire: member.created_at,
                names: proposal.people.iter().map(|one| one.name.clone()).collect(),
                plan: None,
                heard: false,
                asked_since: false,
                proposal: proposal.clone(),
            });
            Ok(Suggested {
                proposal,
                waited: false,
            })
        })??;
        log::info!(
            "[crew] {} suggested team {} with {} people in chat {}",
            member.id,
            suggested.proposal.id,
            suggested.proposal.people.len(),
            redact_session_id(chat)
        );
        Ok(suggested)
    }

    pub(super) fn most(&self) -> Most {
        Most {
            members: self.max_members,
            groups: self.max_groups,
        }
    }

    /// The user wrote to the member whose chat is `chat`, so a no from before
    /// does not stand in the way of another team any more.
    pub(in crate::crew) fn user_writes_in(&self, chat: &str) {
        let Some(member) = self.member_working_in(chat) else {
            return;
        };
        let changed = self.teams.change(|file| {
            let of = file.teams.iter_mut();
            let of = of.filter(|kept| kept.is_of(&member.id, member.created_at));
            for kept in of.filter(|kept| kept.proposal.state == CrewTeamState::Refused) {
                kept.asked_since = true;
            }
        });
        if let Err(error) = changed {
            log::warn!(
                "[crew] that the user wrote again was not saved ({})",
                error.code()
            );
        }
    }
}

fn named(people: &[CrewTeamPerson]) -> Vec<(&str, &str)> {
    let people = people.iter();
    people
        .map(|one| (one.key.as_str(), one.name.as_str()))
        .collect()
}

fn is_same_team(one: &CrewTeamProposal, other: &CrewTeamProposal) -> bool {
    (&one.people, &one.group) == (&other.people, &other.group)
}

/// `text` without the space around it: one line of 1 to `most` characters.
fn line(what: &str, text: &str, most: usize) -> Result<String, NotSuggested> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > most || text.contains(char::is_control) {
        return Err(invalid(format!(
            "{what} must be one line of 1 to {most} characters"
        )));
    }
    Ok(text.to_string())
}

fn text(what: &str, text: &str, most: usize) -> Result<String, NotSuggested> {
    let text = text.trim();
    if text.is_empty() || text.len() > most {
        return Err(invalid(format!("{what} must have 1 to {most} bytes")));
    }
    Ok(text.to_string())
}

/// The proposal that `team` of `member` is. Where it was made is set later.
fn read(
    member: &CrewMember,
    team: TeamInput,
    crew: &CrewState,
) -> Result<CrewTeamProposal, NotSuggested> {
    if team.people.len() > MAX_PEOPLE {
        return Err(invalid(format!("suggest at most {MAX_PEOPLE} people")));
    }
    let people = team.people.iter().enumerate();
    let people = people.map(|(at, one)| person(at, one));
    let people = people.collect::<Result<Vec<_>, _>>()?;
    let group = team.group.as_ref();
    let group = group.map(|group| read_group(group, &people, member, crew));
    Ok(CrewTeamProposal {
        id: uuid::Uuid::new_v4().to_string(),
        member_id: member.id.clone(),
        from: crate::crew::remembered::plain(
            troupe_protocol::ws::CrewNoteBy::Member,
            crate::crew::store::now_ms(),
        ),
        state: CrewTeamState::Open,
        people,
        group: group.transpose()?,
        missing: Vec::new(),
        closed_at: None,
    })
}

fn person(at: usize, one: &TeamPersonInput) -> Result<CrewTeamPerson, NotSuggested> {
    let name = line("a name", &one.name, MAX_NAME_CHARS)?;
    if one.apps.len() > MAX_APPS {
        return Err(invalid(format!("{name} may wish for {MAX_APPS} apps")));
    }
    let apps = one.apps.iter();
    let apps = apps.map(|app| line("the name of an app", app, MAX_NAME_CHARS));
    Ok(CrewTeamPerson {
        key: format!("p{}", at + 1),
        title: line(&format!("the title of {name}"), &one.title, MAX_NAME_CHARS)?,
        role: text(&format!("the role of {name}"), &one.role, MAX_ROLE_BYTES)?,
        why: line(&format!("why for {name}"), &one.why, MAX_WHY_CHARS)?,
        apps: apps.collect::<Result<_, _>>()?,
        member_id: None,
        name,
    })
}

fn read_group(
    group: &TeamGroupInput,
    people: &[CrewTeamPerson],
    member: &CrewMember,
    crew: &CrewState,
) -> Result<CrewTeamGroup, NotSuggested> {
    let seat = |name: &String| seat(name.trim(), people, member, crew);
    let mut members = Vec::new();
    for name in &group.members {
        let seat = seat(name)?;
        if !members.contains(&seat) {
            members.push(seat);
        }
    }
    Ok(CrewTeamGroup {
        name: line("the name of the group", &group.name, MAX_NAME_CHARS)?,
        brief: text("the brief of the group", &group.brief, MAX_BRIEF_BYTES)?,
        members,
        lead: group.lead.as_ref().map(seat).transpose()?,
        group_id: None,
    })
}

/// Who `name` is. Somebody new goes before a teammate: that both have the name is
/// told by [`check`].
fn seat(
    name: &str,
    people: &[CrewTeamPerson],
    member: &CrewMember,
    crew: &CrewState,
) -> Result<CrewTeamSeat, NotSuggested> {
    if let Some(new) = people.iter().find(|one| is_same_name(&one.name, name)) {
        return Ok(CrewTeamSeat::Person {
            key: new.key.clone(),
        });
    }
    if name.eq_ignore_ascii_case("me") {
        return Ok(CrewTeamSeat::Member {
            id: member.id.clone(),
        });
    }
    let by_id = crew.member(name);
    let mut by_name = crew
        .members
        .iter()
        .filter(|one| is_same_name(&one.name, name));
    let found = match (by_id, by_name.next(), by_name.next()) {
        (Some(one), _, _) | (None, Some(one), None) => one,
        (None, Some(_), Some(_)) => {
            return Err(invalid(format!(
                "more than one teammate is called {name:?}; use the id"
            )));
        }
        (None, None, _) => {
            return Err(no(
                "unknown_teammate",
                format!(
                    "the group names {name:?}, who is neither in people nor on the crew; \
                     teammates are: {}",
                    names(crew)
                ),
            ));
        }
    };
    Ok(CrewTeamSeat::Member {
        id: found.id.clone(),
    })
}

fn names(crew: &CrewState) -> String {
    let members = crew.members.iter();
    let names: Vec<String> = members
        .map(|member| format!("{} ({})", member.name, member.id))
        .collect();
    names.join(", ")
}

/// What the member reads when its team cannot be made.
fn told(refused: &CrewTeamRefused, team: &CrewTeamProposal, crew: &CrewState) -> NotSuggested {
    let of = refused.person.as_deref();
    let person = team.people.iter().find(|one| Some(one.key.as_str()) == of);
    let person = person.map_or("", |one| one.name.as_str());
    match refused.reason {
        CrewTeamRefusal::NameTaken if refused.member_id.is_some() => no(
            "name_taken",
            format!(
                "{person:?} is already on the crew; give the new one another name, or hand the \
                 work to who is there. On the crew: {}",
                names(crew)
            ),
        ),
        CrewTeamRefusal::NameTaken => no(
            "name_taken",
            format!("two of these people are called {person:?}; give each another name"),
        ),
        CrewTeamRefusal::GroupNameTaken => no(
            "group_name_taken",
            "a group has that name; use another one, or leave the group out",
        ),
        CrewTeamRefusal::CrewFull => no(
            "crew_full",
            format!(
                "the crew has room for {} more people; suggest fewer, or tell the user",
                refused.room.unwrap_or_default()
            ),
        ),
        CrewTeamRefusal::TooManyGroups => no(
            "too_many_groups",
            "the crew can have no more groups; leave the group out",
        ),
        CrewTeamRefusal::LeadLeftOut => no(
            "lead_left_out",
            "who leads the group must be one of its members",
        ),
        CrewTeamRefusal::EmptyGroup => invalid("the group needs somebody in it"),
        CrewTeamRefusal::Nothing => invalid("suggest people, a group, or both"),
        CrewTeamRefusal::MemberGone | CrewTeamRefusal::Closed | CrewTeamRefusal::Unknown => {
            invalid(TeamError::from(refused.clone()).to_string())
        }
    }
}
