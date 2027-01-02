//! A person says yes or no to a team. Yes makes all of it at once, or nothing.

use std::collections::{HashMap, HashSet};

use serde_json::json;
use troupe_protocol::ws::{
    CrewTeamAnswerPayload, CrewTeamGroup, CrewTeamHire, CrewTeamProposal, CrewTeamRefusal,
    CrewTeamRefused, CrewTeamSeat, CrewTeamState,
};

use super::check::{check, refusal};
use super::{Kept, Plan, TeamError};
use crate::crew::model::{
    validate_group, validate_member, validate_role, CrewError, CrewGroup, CrewMember, CrewState,
    MemberId, MAX_ID_CHARS,
};
use crate::crew::private::Retired;
use crate::crew::store::{now_ms, persist, CrewStore, Durability};
use crate::telemetry::{catalog::TelemetryEvent, record};

/// The largest `-<n>` an id gets.
const MAX_ID_SUFFIX: u32 = 999;

/// What the press did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    pub proposal: CrewTeamProposal,
    /// This press made it, so who suggested it goes on now.
    pub is_new: bool,
}

impl CrewStore {
    /// What a person says to a team, with what they changed on the card. The same
    /// again answers what became of it. A yes after a crash or a full disk goes on
    /// where it stood.
    pub fn answer_team(&self, said: &CrewTeamAnswerPayload) -> Result<Answered, TeamError> {
        let _writer = self.writer.lock();
        let next = self.prepare()?;
        let id = said.proposal_id.as_str();
        let kept = self.teams.find(id).ok_or(TeamError::Unknown)?;
        let (state, yes) = (kept.proposal.state, said.yes);
        match (state, yes) {
            (CrewTeamState::Made, true) | (CrewTeamState::Refused, false) => {
                return Ok(Answered {
                    proposal: kept.proposal,
                    is_new: false,
                });
            }
            (CrewTeamState::Open, false) => {
                self.edit_team(id, |kept| kept.close(CrewTeamState::Refused))?;
                log::info!("[crew] team {id} was refused");
            }
            (CrewTeamState::Open, true) => self.make_team(kept, said, next)?,
            (CrewTeamState::Making, true) => {
                let landed = kept.plan.as_ref().is_some_and(|plan| plan.landed(&next));
                if landed {
                    // The record may be there and not be safe on the disk yet.
                    if let Durability::VisibleNotDurable(error) = persist(&self.path, &next)? {
                        return Err(error.into());
                    }
                    self.finish_team(id)?;
                } else {
                    self.edit_team(id, back)?;
                    let kept = self.teams.find(id).ok_or(TeamError::Unknown)?;
                    self.make_team(kept, said, next)?;
                }
            }
            _ => {
                return Err(CrewTeamRefused {
                    current: Some(Box::new(kept.proposal)),
                    ..refusal(CrewTeamRefusal::Closed)
                }
                .into());
            }
        }
        let proposal = self.teams.find(id).ok_or(TeamError::Unknown)?.proposal;
        Ok(Answered {
            is_new: proposal.state == CrewTeamState::Made,
            proposal,
        })
    }

    /// Finishes what the last host began to make. What did not reach the crew
    /// record waits for a person again, as it was.
    pub(in crate::crew) fn finish_teams(&self) {
        if self.writable().is_err() {
            return;
        }
        let _writer = self.writer.lock();
        for (id, plan) in self.teams.being_made() {
            let crew = self.state();
            let done = if plan.landed(&crew) {
                self.finish_team(&id)
            } else {
                self.edit_team(&id, back)
            };
            match done {
                Ok(()) => log::info!("[crew] went on with team {id} of the last start"),
                Err(error) => log::warn!("[crew] team {id} is not done ({})", error.code()),
            }
        }
    }

    fn edit_team(&self, id: &str, edit: impl FnOnce(&mut Kept)) -> Result<(), CrewError> {
        self.teams.change(|file| {
            if let Some(kept) = file.of(id) {
                edit(kept);
            }
        })
    }

    fn make_team(
        &self,
        kept: Kept,
        said: &CrewTeamAnswerPayload,
        mut next: CrewState,
    ) -> Result<(), TeamError> {
        let id = kept.proposal.id.clone();
        let suggested: HashMap<&str, &str> = kept
            .proposal
            .people
            .iter()
            .map(|one| (one.key.as_str(), one.role.as_str()))
            .collect();
        let mut keys = HashSet::new();
        let hires: Vec<&CrewTeamHire> = said
            .people
            .iter()
            .filter(|hire| suggested.contains_key(hire.key.as_str()) && keys.insert(&hire.key))
            .collect();
        let names: Vec<(&str, &str)> = hires
            .iter()
            .map(|hire| (hire.key.as_str(), hire.name.as_str()))
            .collect();
        check(&names, said.group.as_ref(), &next, self.most())?;

        let by = next.member(&kept.proposal.member_id);
        let agent = by.map(|member| member.brain.agent_id.clone());
        let agent = agent.ok_or(TeamError::Unknown)?;
        let mut people = Vec::new();
        for hire in &hires {
            let member = self.hire(hire, &agent, &next)?;
            next.members.push(member.clone());
            people.push(((*hire).clone(), member));
        }
        let group = said.group.as_ref();
        let group = group.map(|group| self.add_group(group, &people, &mut next));
        let plan = Plan {
            people,
            group: group.transpose()?,
            before: kept.proposal.clone(),
        };
        let hired = plan.people.len();
        self.edit_team(&id, |kept| begin(kept, plan))?;
        let unsynced = match self.save_visible(next) {
            Ok((_, unsynced)) => unsynced,
            Err(error) => {
                // Nothing was made, so the card waits again.
                if let Err(error) = self.edit_team(&id, back) {
                    log::warn!("[crew] team {id} was not put back ({})", error.code());
                }
                return Err(error.into());
            }
        };
        for _ in 0..hired {
            record(TelemetryEvent::CrewMemberHired);
        }
        for hire in hires {
            // An AI wrote what was suggested. Only what differs is the user's.
            self.user_wrote(None, &hire.role, suggested[hire.key.as_str()]);
        }
        log::info!("[crew] team {id} is made: {hired} people were hired");
        self.finish_team(&id)?;
        unsynced.map_or(Ok(()), |error| Err(error.into()))
    }

    /// The member that `hire` becomes: as one that was hired by hand, with the
    /// agent of who suggested it and nothing else given.
    fn hire(
        &self,
        hire: &CrewTeamHire,
        agent: &str,
        crew: &CrewState,
    ) -> Result<CrewMember, TeamError> {
        validate_role(&hire.role)?;
        let id = free_id(&hire.name, "teammate", |id| {
            crew.member(id.as_str()).is_none() && self.refuse_a_let_go_id(id, crew).is_ok()
        })?;
        let mut member = by_hand::<CrewMember>(json!({
            "id": id.as_str(),
            "name": hire.name,
            "title": hire.title,
            "avatar": hire.avatar,
            "brain": { "agentId": agent },
        }))?;
        validate_member(&mut member, crew)?;
        member.created_at = self.next_hire();
        Ok(member)
    }

    /// Puts `group` into `next`, which has `people` already. Who was left out has
    /// no seat in it.
    fn add_group(
        &self,
        group: &CrewTeamGroup,
        people: &[(CrewTeamHire, CrewMember)],
        next: &mut CrewState,
    ) -> Result<CrewGroup, TeamError> {
        let member = |seat: &CrewTeamSeat| match seat {
            CrewTeamSeat::Member { id } => Some(id.clone()),
            CrewTeamSeat::Person { key } => {
                let hired = people.iter().find(|(hire, _)| hire.key == *key);
                hired.map(|(_, member)| member.id.clone())
            }
        };
        let id = free_id(&group.name, "group", |id| next.group(id.as_str()).is_none())?;
        let members: Vec<String> = group.members.iter().filter_map(member).collect();
        let mut made = by_hand::<CrewGroup>(json!({
            "id": id.as_str(),
            "name": group.name,
            "brief": group.brief,
            "members": members,
            "lead": group.lead.as_ref().and_then(member),
        }))?;
        validate_group(&mut made, next)?;
        made.touch();
        // As for one that is made by hand: nothing of an earlier group with the
        // id is this one's.
        let gone = Retired::new(&made.id);
        next.group_deleted(&gone, now_ms());
        self.retire(&gone)?;
        next.groups.push(made.clone());
        next.group_changed(&made.id, &[], now_ms());
        Ok(made)
    }

    /// Writes the roles that are not there yet, and says what is still missing.
    /// The crew record has everybody. A role that somebody wrote since stays.
    fn finish_team(&self, id: &str) -> Result<(), CrewError> {
        let Some(plan) = self.teams.find(id).and_then(|kept| kept.plan) else {
            return Ok(());
        };
        let crew = self.state();
        let mut missing = Vec::new();
        for (hire, member) in &plan.people {
            let now = crew.member(&member.id);
            if now.is_none_or(|now| now.created_at != member.created_at) {
                // Let go since.
                continue;
            }
            if !self.has_role(&member.id, &hire.role) {
                missing.push(hire.key.clone());
            }
        }
        let is_done = missing.is_empty();
        let noted = self.edit_team(id, |kept| {
            kept.proposal.missing = missing;
            if is_done {
                kept.close(CrewTeamState::Made);
            }
        });
        // Also when that was not saved: everybody is on the crew.
        self.announce();
        noted
    }

    /// Writes `role` into the home of the new member `id` unless it has one.
    fn has_role(&self, id: &str, role: &str) -> bool {
        let Ok(id) = MemberId::parse(id) else {
            return false;
        };
        match self.homes.role_if_readable(&id) {
            None => return false,
            Some(now) if !now.text.is_empty() => return true,
            Some(_) => {}
        }
        match self.homes.ensure(&id, Some(role)) {
            Ok(_) => true,
            Err(error) => {
                log::warn!("[crew] the role of {id} was not saved: {}", error.source);
                false
            }
        }
    }
}

impl super::Teams {
    fn being_made(&self) -> Vec<(String, Plan)> {
        let file = self.file.lock();
        let teams = file.teams.iter();
        let made = teams.filter_map(|kept| Some((kept.proposal.id.clone(), kept.plan.clone()?)));
        made.collect()
    }
}

/// The card shows what will be there, and everybody's id.
fn begin(kept: &mut Kept, plan: Plan) {
    kept.proposal.state = CrewTeamState::Making;
    for person in &mut kept.proposal.people {
        let hired = plan.people.iter().find(|(hire, _)| hire.key == person.key);
        if let Some((hire, member)) = hired {
            person.name.clone_from(&member.name);
            person.title.clone_from(&member.title);
            person.role.clone_from(&hire.role);
            person.member_id = Some(member.id.clone());
        }
    }
    if let Some(made) = &plan.group {
        let seat = |id: &String| {
            let mut people = kept.proposal.people.iter();
            let new = people.find(|one| one.member_id.as_ref() == Some(id));
            new.map_or_else(
                || CrewTeamSeat::Member { id: id.clone() },
                |one| CrewTeamSeat::Person {
                    key: one.key.clone(),
                },
            )
        };
        kept.proposal.group = Some(CrewTeamGroup {
            name: made.name.clone(),
            brief: made.brief.clone(),
            members: made.members.iter().map(seat).collect(),
            lead: made.lead.as_ref().map(seat),
            group_id: Some(made.id.clone()),
        });
    }
    kept.plan = Some(plan);
}

/// Nothing of it was made: it waits as it did.
fn back(kept: &mut Kept) {
    if let Some(plan) = kept.plan.take() {
        kept.proposal = plan.before;
    }
}

/// What a client's request with these fields would be, so that everything else
/// is as when a person does it by hand.
fn by_hand<T: serde::de::DeserializeOwned>(fields: serde_json::Value) -> Result<T, CrewError> {
    serde_json::from_value(fields).map_err(|error| CrewError::Invalid(error.to_string()))
}

/// An id made from `name` that `is_free`: `scout`, else `scout-2`.
fn free_id(
    name: &str,
    fallback: &str,
    is_free: impl Fn(&MemberId) -> bool,
) -> Result<MemberId, CrewError> {
    let mut slug = String::new();
    for c in name.chars().take(MAX_ID_CHARS) {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = match slug.trim_end_matches('-') {
        "" => fallback,
        slug => slug,
    };
    let numbered = (2..=MAX_ID_SUFFIX).map(|n| {
        let end = format!("-{n}");
        let most = slug.len().min(MAX_ID_CHARS - end.len());
        format!("{}{end}", slug[..most].trim_end_matches('-'))
    });
    let mut ids = std::iter::once(slug.to_string())
        .chain(numbered)
        .filter_map(|id| MemberId::parse(&id).ok());
    ids.find(|id| is_free(id))
        .ok_or_else(|| CrewError::Invalid("no id is free for that name; use another one".into()))
}
