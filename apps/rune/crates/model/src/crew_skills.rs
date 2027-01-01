//! What the teammates know how to do: the `skills` scope of the Crew watch, and which turn a change, a
//! suggestion or a use of a skill stands under.

use serde_json::Value;
pub use troupe_crew_words::sent_by_app::{TEACH, teach_in_group};
use troupe_protocol::ws::{
    CrewMemberSkills, CrewSkill, CrewSkillChange, CrewSkillChangeKind, CrewSkillOffer, CrewSkillOfferState as Offered, CrewSkillUse, CrewSkills,
    WsError,
};

use crate::crew_remembered::stands_under;

pub const SCOPE: &str = "skills";
/// How many letters a name, the line that says when, and every other line can have.
pub const MAX_NAME: usize = 60;
pub const MAX_WHEN: usize = 120;
pub const MAX_LINE: usize = 240;
pub const MAX_STEPS: usize = 12;
pub const MAX_LOOK_OUT: usize = 6;
/// The host keeps the words of the newest changes of each teammate, so many of them. An older one
/// cannot be taken back whatever happened since.
const TAKES_BACK: usize = 20;
/// How many skills a teammate can have.
pub const MAX_SKILLS: usize = 60;
/// How many skills a teammate can have switched on.
pub const MAX_ON: usize = 20;

/// Whether the skills are known, and why not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    Ready,
    /// The host does not know skills.
    Unsupported,
    Failed,
}

/// The skills of everybody, as the host told them last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skills {
    pub status: Status,
    members: Vec<CrewMemberSkills>,
    changes: Vec<CrewSkillChange>,
}

impl Skills {
    /// The whole list as a frame of the scope has it. An older host answers a scope it does not know
    /// with its Crew view, which has no changes.
    pub fn replace(&mut self, frame: &Value) {
        if frame.get("changes").is_none() {
            *self = Self { status: Status::Unsupported, ..Self::default() };
            return;
        }
        let Ok(CrewSkills { members, mut changes }) = serde_json::from_value(frame.clone()) else {
            self.status = Status::Failed;
            return;
        };
        // An answer can be newer than a frame that was already on its way.
        for change in &mut changes {
            if let Some(known) = self.change(&change.id).filter(|known| known.rev > change.rev) {
                change.clone_from(known);
            }
        }
        *self = Self { status: Status::Ready, members, changes };
    }

    /// The host refused the scope. What was known stays when it only could not answer now: the link asks
    /// again by itself.
    pub fn refuse(&mut self, error: &WsError) {
        if error.code == "unsupported" {
            *self = Self { status: Status::Unsupported, ..Self::default() };
        } else if error.code != "rate_limited" && self.status != Status::Ready {
            self.status = Status::Failed;
        }
    }

    /// One teammate's skills. None while they are not known, and for somebody the host does not name:
    /// they have none, and learn.
    #[must_use]
    pub fn of(&self, member: &str) -> Option<&CrewMemberSkills> {
        let known = self.status == Status::Ready;
        self.members.iter().find(|one| known && one.member_id == member)
    }

    /// Whether the teammate writes down by themselves how the person wants things done. None while it
    /// is not known.
    #[must_use]
    pub fn learns(&self, member: &str) -> Option<bool> {
        (self.status == Status::Ready).then(|| self.of(member).is_none_or(|one| one.learns))
    }

    /// The teammate has skills that the host cannot read, so the list is empty and none can be changed.
    #[must_use]
    pub fn unreadable(&self, member: &str) -> bool {
        self.of(member).is_some_and(|one| one.read_only == Some(true))
    }

    #[must_use]
    pub fn list(&self, member: &str) -> &[CrewSkill] {
        self.of(member).map_or(&[][..], |one| one.skills.as_slice())
    }

    #[must_use]
    pub fn skill(&self, member: &str, id: &str) -> Option<&CrewSkill> {
        self.list(member).iter().find(|skill| skill.id == id)
    }

    /// Those that the teammate follows in their own chat, or in `group`: one that was learned in a
    /// group that keeps to itself counts there and nowhere else.
    pub fn usable<'a>(&'a self, member: &str, group: Option<&'a str>) -> impl Iterator<Item = &'a CrewSkill> {
        let here = move |skill: &&CrewSkill| skill.on && (skill.only_in.is_none() || skill.only_in.as_deref() == group);
        self.list(member).iter().filter(here)
    }

    /// Those that wait for the person's answer, the oldest first.
    pub fn waiting(&self, member: &str) -> impl Iterator<Item = &CrewSkillOffer> {
        self.of(member).into_iter().flat_map(|one| &one.offers).filter(|offer| offer.state == Offered::Open)
    }

    #[must_use]
    pub fn offer(&self, member: &str, id: &str) -> Option<&CrewSkillOffer> {
        self.of(member)?.offers.iter().find(|offer| offer.id == id)
    }

    /// Every change the host still has, the oldest first.
    #[must_use]
    pub fn changes(&self) -> &[CrewSkillChange] {
        &self.changes
    }

    #[must_use]
    pub fn change(&self, id: &str) -> Option<&CrewSkillChange> {
        self.changes.iter().find(|change| change.id == id)
    }

    /// The newest deletion of a skill, when it was not taken back.
    #[must_use]
    pub fn deletion(&self, member: &str, skill: &str) -> Option<&CrewSkillChange> {
        let mut newest = self.changes.iter().rev().filter(|change| change.member_id == member && change.skill_id == skill);
        newest.find(|change| change.kind == CrewSkillChangeKind::Deleted).filter(|change| !change.undone)
    }

    /// Whether `change` cannot be taken back because the skill was changed after it.
    #[must_use]
    pub fn changed_since(&self, change: &CrewSkillChange) -> bool {
        let mut newer = self.changes.iter().filter(|other| other.member_id == change.member_id && other.rev > change.rev);
        !change.can_undo && newer.clone().any(|other| other.skill_id == change.skill_id) && newer.nth(TAKES_BACK - 1).is_none()
    }

    /// What the turn with the chat's own id `turn` changed, or work that went on after it and has no
    /// place of its own: `placed` says whether another turn has one.
    #[must_use]
    pub fn changes_of(&self, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Vec<&CrewSkillChange> {
        self.changes.iter().filter(|change| stands_under(&change.from, chat, turn, &placed)).collect()
    }

    /// What that turn suggested, whatever became of it since, each with whose it is.
    #[must_use]
    pub fn offers_of(&self, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Vec<(&str, &CrewSkillOffer)> {
        self.offers().filter(|(_, offer)| stands_under(&offer.from, chat, turn, &placed)).collect()
    }

    /// Every suggestion the host still has, each with whose it is.
    pub fn offers(&self) -> impl Iterator<Item = (&str, &CrewSkillOffer)> {
        self.members.iter().flat_map(|one| one.offers.iter().map(move |offer| (one.member_id.as_str(), offer)))
    }

    /// Whether a skill was followed in `chat` at all. Most talks have none, and need not ask for each
    /// of their turns.
    #[must_use]
    pub fn followed_in(&self, chat: &str) -> bool {
        self.members.iter().flat_map(|one| &one.last_uses).any(|one| one.from.chat_id.as_deref() == Some(chat))
    }

    /// The skills that turn followed.
    #[must_use]
    pub fn uses_of(&self, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Vec<&CrewSkillUse> {
        let all = self.members.iter().flat_map(|one| &one.last_uses);
        all.filter(|one| stands_under(&one.from, chat, turn, &placed)).collect()
    }

    /// Everything of one teammate, as the host answered.
    pub fn put(&mut self, member: CrewMemberSkills) {
        let id = member.member_id.clone();
        *self.entry(&id) = member;
    }

    fn entry(&mut self, member: &str) -> &mut CrewMemberSkills {
        let at = self.members.iter().position(|one| one.member_id == member).unwrap_or_else(|| {
            let (member_id, learns) = (member.to_owned(), true);
            self.members.push(CrewMemberSkills { member_id, learns, skills: vec![], offers: vec![], last_uses: vec![], read_only: None });
            self.members.len() - 1
        });
        &mut self.members[at]
    }

    /// One skill as the host answered.
    pub fn put_skill(&mut self, member: &str, skill: CrewSkill) {
        let skills = &mut self.entry(member).skills;
        match skills.iter_mut().find(|known| known.id == skill.id) {
            Some(known) => *known = skill,
            None => skills.push(skill),
        }
    }

    /// The host answered that the skill is deleted.
    pub fn drop_skill(&mut self, member: &str, id: &str) {
        self.entry(member).skills.retain(|skill| skill.id != id);
    }

    /// One change as the host answered. An answer and the frame about it come in either order.
    pub fn put_change(&mut self, change: CrewSkillChange) {
        match self.changes.iter_mut().find(|known| known.id == change.id) {
            Some(known) if known.rev >= change.rev => {}
            Some(known) => *known = change,
            None => self.changes.push(change),
        }
    }

    /// One suggestion as the host answered.
    pub fn put_offer(&mut self, member: &str, offer: CrewSkillOffer) {
        let offers = &mut self.entry(member).offers;
        match offers.iter_mut().find(|known| known.id == offer.id) {
            Some(known) => *known = offer,
            None => offers.push(offer),
        }
    }
}

/// The words that ask for a skill. The host tells each teammate their skills by name, and to use one
/// that the person names. After the name of who is asked they go on in the same sentence.
#[must_use]
pub fn ask_for(skill: &str, after_name: bool) -> String {
    let start = if after_name { "use" } else { "Use" };
    format!("{start} your skill \"{skill}\".")
}

#[cfg(test)]
#[path = "crew_skills_tests.rs"]
mod tests;
