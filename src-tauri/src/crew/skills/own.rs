//! What a member does with its own skills, from the chat it works in: it opens
//! one, and it saves what it learned. See `crate::acp::host_mcp::skill_tools`.

use troupe_protocol::ws::CrewSkillUse;

use super::decide::{decide, not_done, own, Moment};
use super::proof::NoSave;
use super::{tell, Book, Lesson, NotDone, Skill, SkillError, Wish};
use crate::crew::model::CrewMember;
use crate::crew::place::Place;
use crate::crew::rooms::{
    at_work_in, began_on_phone, chat_turn_of, left_something_in, unseen_in, unseen_without_a_turn,
};
use crate::crew::store::CrewStore;

/// What became of a skill that a member wanted to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Learned {
    Saved,
    /// The user is asked first.
    Waits,
}

const NO_TURN: &str = "This only works while you answer in this chat, and nowhere else.";

/// The turns that began what `chat` works on now.
fn works_for(chat: &str) -> Vec<String> {
    at_work_in(chat)
        .into_iter()
        .chain(chat_turn_of(chat))
        .collect()
}

impl CrewStore {
    /// The skills of the hire `hire` of `member` as it may use them now. `None`
    /// when they cannot be read here.
    fn own_skills(&self, member: &str, hire: u64) -> Option<Book> {
        self.skills.writable(member).ok()?;
        let mut book = self.skills.book(member, hire);
        book.learns &= self.writable().is_ok();
        Some(book)
    }

    fn may_tell_skill(&self, skill: &Skill, place: &Place) -> bool {
        self.may_tell(&skill.learned_in(), place)
    }

    fn keeps_to_itself(&self, place: &Place) -> bool {
        let group = place.group().map(str::to_string);
        group.is_some_and(|group| !self.may_tell(&[group], &Place::Personal))
    }

    /// What a session in `place` is told of the skills, if anything, and
    /// whether the member learns.
    pub(in crate::crew) fn skills_told(
        &self,
        member: &str,
        hire: u64,
        place: &Place,
    ) -> (Option<String>, bool) {
        let Some(book) = self.own_skills(member, hire) else {
            return (None, false);
        };
        let may_tell = |skill: &Skill| self.may_tell_skill(skill, place);
        let block = tell::block(&book, may_tell, self.keeps_to_itself(place));
        (block, book.learns)
    }

    fn who_works_in(&self, chat: &str) -> Result<(CrewMember, Place), NotDone> {
        let member = self.member_working_in(chat);
        let Some(who) = member.zip(self.place_of(chat)) else {
            return not_done(
                "not_a_member_chat",
                "Only a teammate has skills, in its own chats.",
            );
        };
        Ok(who)
    }

    /// The skill `name` of the member that works in `chat`, whole, or without a
    /// name the list of all of them. Opening one counts as a use of it.
    pub fn open_own_skill(&self, chat: &str, name: Option<&str>) -> Result<String, NotDone> {
        let (member, place) = self.who_works_in(chat)?;
        if !self.skills.answers.is_running(chat) {
            return not_done("no_turn", NO_TURN);
        }
        let Some(book) = self.own_skills(&member.id, member.created_at) else {
            return not_done("not_readable", "Your skills cannot be read now.");
        };
        let may_tell = |skill: &Skill| self.may_tell_skill(skill, &place);
        let Some(name) = name.filter(|name| !name.trim().is_empty()) else {
            let told = book.skills.iter();
            let told = told.filter(|skill| skill.on && may_tell(skill));
            let lines: Vec<String> = told.map(tell::line).collect();
            return Ok(if lines.is_empty() {
                "You have no skills yet.".to_string()
            } else {
                lines.join("\n")
            });
        };
        let skill = own(&book, name, &may_tell)?;
        if self.skills.answers.opens(chat, &skill.id) {
            self.count_skill_use(&member.id, chat, &skill.id);
        }
        Ok(tell::opened(skill, book.learns))
    }

    /// A count that is lost costs nothing, so the member does not hear of it.
    fn count_skill_use(&self, member: &str, chat: &str, id: &str) {
        let Some(from) = self.works_from(chat) else {
            return;
        };
        let counted = self.change_skills(member, |book| {
            let skill = book.skill_mut(id)?;
            skill.uses += 1;
            skill.last_used_at = Some(from.at);
            let used = CrewSkillUse {
                skill_id: id.to_string(),
                name: skill.text.name.clone(),
                from,
            };
            book.last_uses.push(used);
            Ok::<(), SkillError>(())
        });
        if let Err(error) = counted {
            log::info!("[crew] a use of a skill was not counted ({})", error.code());
        }
    }

    /// Saves `wish` for the member that answers in `chat`, or asks the user, as
    /// [`decide`] says. Once for each message of the user.
    pub fn learn_own_skill(&self, chat: &str, wish: &Wish) -> Result<Learned, NotDone> {
        let (member, place) = self.who_works_in(chat)?;
        let answers = &self.skills.answers;
        let claim = match answers.claim(chat) {
            Ok(claim) => claim,
            Err(NoSave::NoTurn) => return not_done("no_turn", NO_TURN),
            Err(NoSave::OnePerMessage) => {
                return not_done(
                    "one_per_message",
                    "You saved or suggested a skill for this message already.",
                )
            }
        };
        let learned = self.learn_as_said(chat, &member, &place, wish);
        if learned.is_err() {
            answers.give_back(chat, claim);
        }
        learned
    }

    fn learn_as_said(
        &self,
        chat: &str,
        member: &CrewMember,
        place: &Place,
        wish: &Wish,
    ) -> Result<Learned, NotDone> {
        let said = self.said_in(chat).unwrap_or_default();
        let Some(from) = self.works_from(chat) else {
            return not_done("no_turn", NO_TURN);
        };
        let turns = works_for(chat);
        let unseen = |turn: &String| unseen_in(turn).is_some();
        let moment = Moment {
            said: &said,
            from,
            is_private: self.keeps_to_itself(place),
            on_phone: turns.iter().any(|turn| began_on_phone(turn)),
            has_unseen: turns.iter().any(unseen) || unseen_without_a_turn(chat).is_some(),
            may_tell: &|skill: &Skill| self.may_tell_skill(skill, place),
        };
        let mut learned = Learned::Saved;
        self.learn(&member.id, |book| {
            let lesson = decide(book, wish, &moment)?;
            if matches!(lesson, Lesson::Ask(..)) {
                learned = Learned::Waits;
            }
            Ok::<Lesson, NotDone>(lesson)
        })?;
        left_something_in(chat);
        Ok(learned)
    }
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
