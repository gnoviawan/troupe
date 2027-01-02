//! What a team has to be so that it can be made. The same is asked when a member
//! suggests it and when a person presses it: the crew may have changed.

use troupe_protocol::ws::{CrewTeamGroup, CrewTeamRefusal, CrewTeamRefused, CrewTeamSeat};

use crate::crew::model::CrewState;

/// How many members and groups the crew may have.
#[derive(Clone, Copy)]
pub(super) struct Most {
    pub(super) members: usize,
    pub(super) groups: usize,
}

pub(super) fn refusal(reason: CrewTeamRefusal) -> CrewTeamRefused {
    CrewTeamRefused {
        reason,
        person: None,
        member_id: None,
        room: None,
        current: None,
    }
}

/// Whether a person would take both for the same name.
pub(super) fn is_same_name(one: &str, other: &str) -> bool {
    let plain = |name: &str| {
        let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
        words.join(" ")
    };
    plain(one) == plain(other)
}

/// `people` are the key and the name of each.
pub(super) fn check(
    people: &[(&str, &str)],
    group: Option<&CrewTeamGroup>,
    crew: &CrewState,
    most: Most,
) -> Result<(), CrewTeamRefused> {
    if people.is_empty() && group.is_none() {
        return Err(refusal(CrewTeamRefusal::Nothing));
    }
    let room = most.members.saturating_sub(crew.members.len());
    if people.len() > room {
        return Err(CrewTeamRefused {
            room: u32::try_from(room).ok(),
            ..refusal(CrewTeamRefusal::CrewFull)
        });
    }
    for (at, (key, name)) in people.iter().enumerate() {
        let mut members = crew.members.iter();
        let by = members.find(|member| is_same_name(&member.name, name));
        let mut others = people[..at].iter();
        if by.is_some() || others.any(|(_, other)| is_same_name(other, name)) {
            return Err(CrewTeamRefused {
                person: Some((*key).to_string()),
                member_id: by.map(|member| member.id.clone()),
                ..refusal(CrewTeamRefusal::NameTaken)
            });
        }
    }
    group.map_or(Ok(()), |group| check_group(people, group, crew, most))
}

fn check_group(
    people: &[(&str, &str)],
    group: &CrewTeamGroup,
    crew: &CrewState,
    most: Most,
) -> Result<(), CrewTeamRefused> {
    if crew.groups.len() >= most.groups {
        return Err(refusal(CrewTeamRefusal::TooManyGroups));
    }
    let mut groups = crew.groups.iter();
    if groups.any(|other| is_same_name(&other.name, &group.name)) {
        return Err(refusal(CrewTeamRefusal::GroupNameTaken));
    }
    for seat in group.members.iter().chain(&group.lead) {
        match seat {
            CrewTeamSeat::Member { id } if crew.member(id).is_none() => {
                return Err(CrewTeamRefused {
                    member_id: Some(id.clone()),
                    ..refusal(CrewTeamRefusal::MemberGone)
                });
            }
            CrewTeamSeat::Member { .. } | CrewTeamSeat::Person { .. } => {}
        }
    }
    let is_hired = |seat: &CrewTeamSeat| match seat {
        CrewTeamSeat::Person { key } => people.iter().any(|(hired, _)| hired == key),
        CrewTeamSeat::Member { .. } => true,
    };
    if !group.members.iter().any(is_hired) {
        return Err(refusal(CrewTeamRefusal::EmptyGroup));
    }
    let leads = |lead: &CrewTeamSeat| group.members.contains(lead) && is_hired(lead);
    if group.lead.as_ref().is_some_and(|lead| !leads(lead)) {
        return Err(refusal(CrewTeamRefusal::LeadLeftOut));
    }
    Ok(())
}
