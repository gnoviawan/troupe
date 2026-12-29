//! Giving a skill: other members get a copy, and each copy is its member's own
//! from then on. Only a person gives.

use troupe_protocol::ws::{
    CrewSkillGift, CrewSkillGiftState, CrewSkillGivePayload, CrewSkillGiven, CrewSkillOnSame,
    CrewSkillRefusal, CrewSkillText,
};

use super::book::{Book, Draft, MAX_NAME};
use super::change::Origin;
use super::{by_user, SkillError};
use crate::crew::{CrewError, CrewStore};

/// How much of the giver's name goes into the name of a copy.
const MAX_GIVER: usize = 24;

struct Gift {
    giver: String,
    giver_name: String,
    text: CrewSkillText,
}

impl CrewStore {
    /// Gives a copy of a skill to each member in `to`. One who cannot have it, or
    /// has one with that name, keeps nobody else from getting it. The same
    /// request sent twice gives one copy.
    pub fn give_skill(&self, asked: &CrewSkillGivePayload) -> Result<CrewSkillGiven, SkillError> {
        let giver = &asked.member_id;
        let (_, hire) = self.skill_owner(giver)?;
        let book = self.skills.book(giver, hire);
        let skill = book.skill(&asked.skill_id)?;
        if skill.only_in.is_some() {
            return Err(SkillError::refused(CrewSkillRefusal::OnlyInGroup));
        }
        let state = self.state();
        let gift = Gift {
            giver: giver.clone(),
            giver_name: state
                .member(giver)
                .map_or_else(String::new, |giver| giver.name.clone()),
            text: skill.text.clone(),
        };
        let give = |to: &String| {
            let taken = self.change_skills(to, |book| book.take(&gift, asked.on_same));
            let (state, skill_id, on, reason) = match taken {
                Ok(((state, id), book)) => {
                    let is_given = state == CrewSkillGiftState::Given;
                    let skill = book.skill(&id).ok().filter(|_| is_given);
                    (state, Some(id), skill.map(|skill| skill.on), None)
                }
                Err(error) => {
                    log::info!("[crew] {to} was not given a skill ({})", error.code());
                    let why = why_not(&error);
                    (CrewSkillGiftState::Refused, None, None, Some(why))
                }
            };
            CrewSkillGift {
                member_id: to.clone(),
                state,
                skill_id,
                on,
                reason,
            }
        };
        let gifts = asked.to.iter().map(give).collect();
        Ok(CrewSkillGiven { gifts })
    }
}

fn why_not(error: &SkillError) -> CrewSkillRefusal {
    match error {
        SkillError::Refused(refused) => refused.reason,
        SkillError::Crew(CrewError::UnknownMember(_)) => CrewSkillRefusal::MemberIsGone,
        SkillError::Crew(_) | SkillError::Unknown(_) => CrewSkillRefusal::NotSaved,
    }
}

impl Book {
    /// Takes a copy of `gift`. Answers what came of it, and the skill that is
    /// meant.
    fn take(
        &mut self,
        gift: &Gift,
        on_same: Option<CrewSkillOnSame>,
    ) -> Result<(CrewSkillGiftState, String), SkillError> {
        let mut text = gift.text.clone();
        let mut over = None;
        if let Some(theirs) = self.named(&text.name, None) {
            let id = theirs.id.clone();
            // It would go on counting in that group alone, or bring the group's
            // words out with an earlier version.
            let is_private = theirs.only_in.is_some();
            match on_same {
                _ if theirs.text == text && !is_private => {
                    return Ok((CrewSkillGiftState::Given, id));
                }
                None => return Ok((CrewSkillGiftState::SameName, id)),
                Some(CrewSkillOnSame::Replace) if is_private => {
                    return Err(SkillError::refused(CrewSkillRefusal::OnlyInGroup));
                }
                Some(CrewSkillOnSame::Replace) => over = Some(id),
                Some(CrewSkillOnSame::Both) => {
                    text = self.under_another_name(text, &gift.giver_name);
                    if let Some(copy) = self.named(&text.name, None) {
                        return Ok((CrewSkillGiftState::Given, copy.id.clone()));
                    }
                }
            }
        }
        let by = by_user();
        let takes_place = over.is_some();
        let draft = Draft {
            skill_id: over,
            text,
            because: None,
            from: by.clone(),
        };
        let id = self.put(draft, by.clone())?;
        let mut origin = Origin {
            from: by,
            because: None,
            given_by: Some(gift.giver.clone()),
        };
        self.skill_mut(&id)?.swap_origin(&mut origin);
        if takes_place {
            if let Some(change) = self.changes.last_mut() {
                change.origin = Some(origin);
            }
        }
        Ok((CrewSkillGiftState::Given, id))
    }

    /// `text` as "Monthly invoices (from Ana)", with a number when another skill
    /// has that name. A skill that has the name and says the same is this copy.
    fn under_another_name(&self, text: CrewSkillText, giver: &str) -> CrewSkillText {
        let giver: String = giver.chars().take(MAX_GIVER).collect();
        let giver = giver.trim_end();
        let mut number = 1;
        loop {
            let end = if number == 1 {
                format!(" (from {giver})")
            } else {
                format!(" (from {giver} {number})")
            };
            let room = MAX_NAME - end.chars().count();
            let start: String = text.name.chars().take(room).collect();
            let copy = CrewSkillText {
                name: format!("{}{end}", start.trim_end()),
                ..text.clone()
            };
            let other = self.named(&copy.name, None);
            if other.is_none_or(|other| other.text == copy) {
                return copy;
            }
            number += 1;
        }
    }
}

#[cfg(test)]
#[path = "give_tests.rs"]
mod tests;
