//! One change of one skill, and the way back.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{
    CrewNoteFrom, CrewSkillChange, CrewSkillChangeKind, CrewSkillRefusal, CrewSkillText,
};

use super::book::{Book, Skill, MAX_ON, MAX_SKILLS};
use super::similar::TakenBack;
use super::SkillError;
use crate::crew::remembered::WAY_BACK_MS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: String,
    pub(super) rev: u64,
    pub skill_id: String,
    pub name: String,
    pub kind: CrewSkillChangeKind,
    pub because: Option<String>,
    pub from: CrewNoteFrom,
    /// The member learned or suggested it, so taking it back is a no to the
    /// member, also after a person kept it.
    pub is_members_idea: bool,
    pub undone: bool,
    /// Epoch ms.
    pub undone_at: Option<u64>,
    /// Since when a person has the skill out of the way by this change.
    pub(super) gone_at: Option<u64>,
    /// `None` on an older change: it can only be told.
    pub words: Option<Words>,
    /// Of a skill that took the place of another: where the words on the other
    /// side of the change come from.
    pub(super) origin: Option<Origin>,
}

/// Where the words of a skill come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    pub from: CrewNoteFrom,
    pub because: Option<String>,
    pub given_by: Option<String>,
}

/// The words on both sides of a change; `None` where there was no skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub before: Option<CrewSkillText>,
    pub after: Option<CrewSkillText>,
    /// The skill, while this change is why the member does not have it.
    pub(super) aside: Option<Skill>,
}

/// Every line of a skill, in order.
pub(super) fn lines(text: &CrewSkillText) -> Vec<String> {
    let lines = text.steps.iter().chain(&text.look_out);
    lines.map(|line| line.text.clone()).collect()
}

/// What `after` says that `before` does not: its name, when it is used, and its
/// lines.
pub(super) fn new_lines(before: &CrewSkillText, after: &CrewSkillText) -> Vec<String> {
    let mut new = Vec::new();
    if after.name != before.name {
        new.push(after.name.clone());
    }
    if after.when != before.when {
        new.push(after.when.clone());
    }
    let old = lines(before);
    new.extend(lines(after).into_iter().filter(|line| !old.contains(line)));
    new
}

impl Words {
    /// What the skill says as the change left it, and as the next press would
    /// leave it.
    fn here_and_there(&self, undone: bool) -> (Option<&CrewSkillText>, Option<&CrewSkillText>) {
        let (before, after) = (self.before.as_ref(), self.after.as_ref());
        if undone {
            (before, after)
        } else {
            (after, before)
        }
    }
}

impl Change {
    /// `skill_id` got the words `after`. Without `before` it is new.
    pub(super) fn of_words(
        skill_id: &str,
        before: Option<CrewSkillText>,
        after: CrewSkillText,
        from: CrewNoteFrom,
    ) -> Self {
        let kind = if before.is_some() {
            CrewSkillChangeKind::Changed
        } else {
            CrewSkillChangeKind::Learned
        };
        let name = after.name.clone();
        let words = Words {
            before,
            after: Some(after),
            aside: None,
        };
        Self::new(skill_id, name, kind, from, words)
    }

    fn new(
        skill_id: &str,
        name: String,
        kind: CrewSkillChangeKind,
        from: CrewNoteFrom,
        words: Words,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            rev: 0,
            skill_id: skill_id.to_string(),
            name,
            kind,
            because: None,
            from,
            is_members_idea: false,
            undone: false,
            undone_at: None,
            gone_at: None,
            words: Some(words),
            origin: None,
        }
    }
}

impl Change {
    fn is_past(&self, now: u64) -> bool {
        self.gone_at
            .is_some_and(|at| at.saturating_add(WAY_BACK_MS) <= now)
    }
}

impl Book {
    /// A person deletes a skill. Answers the change; of one that is deleted
    /// already the one that did it.
    pub(super) fn delete(&mut self, id: &str, by: CrewNoteFrom) -> Result<String, SkillError> {
        let Some(at) = self.skills.iter().position(|skill| skill.id == id) else {
            let mut newest = self.changes.iter().rev();
            let deleted = newest.find(|change| change.skill_id == id && !change.undone);
            return deleted
                .filter(|change| change.kind == CrewSkillChangeKind::Deleted)
                .map(|change| change.id.clone())
                .ok_or(SkillError::Unknown("skill"));
        };
        let skill = self.skills.remove(at);
        self.close_offers(id, by.at);
        let name = skill.text.name.clone();
        let words = Words {
            before: Some(skill.text.clone()),
            after: None,
            aside: Some(skill),
        };
        let kind = CrewSkillChangeKind::Deleted;
        let gone_at = Some(by.at);
        let change = Change::new(id, name, kind, by, words);
        Ok(self.add_change(Change { gone_at, ..change }))
    }

    /// Whether the skill is as `change` left it, and may be as it was before.
    fn can_flip(&self, change: &Change) -> bool {
        let Some(words) = &change.words else {
            return false;
        };
        let (here, there) = words.here_and_there(change.undone);
        let skill = self.skill(&change.skill_id).ok();
        if here != skill.map(|skill| &skill.text) {
            return false;
        }
        let Some(there) = there else { return true };
        let has_room = self.skills.len() < MAX_SKILLS && words.aside.is_some();
        self.named(&there.name, Some(&change.skill_id)).is_none() && (skill.is_some() || has_room)
    }

    /// Takes the change back, or puts it in place again. Refused, changing
    /// nothing, when the skill was changed since.
    pub(super) fn flip(&mut self, id: &str, undone: bool, now: u64) -> Result<(), SkillError> {
        let found = self.changes.iter().position(|change| change.id == id);
        let at = found.ok_or(SkillError::Unknown("change"))?;
        if self.changes[at].undone == undone {
            return Ok(());
        }
        let refused = || SkillError::refused(CrewSkillRefusal::ChangedSince);
        if !self.can_flip(&self.changes[at]) {
            return Err(refused());
        }
        let skill_id = self.changes[at].skill_id.clone();
        let is_off = self.count_on() >= MAX_ON;
        let words = self.changes[at].words.as_mut().ok_or_else(refused)?;
        let there = words.here_and_there(!undone).1.cloned();
        let skill = self.skills.iter().position(|skill| skill.id == skill_id);
        let is_gone = there.is_none();
        match (skill, there) {
            (Some(skill), Some(text)) => {
                let skill = &mut self.skills[skill];
                skill.change_to(text, now);
                if let Some(origin) = &mut self.changes[at].origin {
                    skill.swap_origin(origin);
                }
            }
            (Some(skill), None) => words.aside = Some(self.skills.remove(skill)),
            (None, _) => {
                let mut skill = words.aside.take().ok_or_else(refused)?;
                skill.rev += 1;
                skill.on &= !is_off;
                // Its file went with it, and another skill may have the folder.
                skill.slug.clear();
                self.skills.push(skill);
            }
        }
        self.close_offers(&skill_id, now);
        self.rev += 1;
        let change = &mut self.changes[at];
        change.rev = self.rev;
        change.undone = undone;
        change.undone_at = undone.then_some(now);
        change.gone_at = is_gone.then_some(now);
        self.taken_back.retain(|taken| taken.change_id != id);
        if undone && change.kind == CrewSkillChangeKind::Learned {
            let after = change.words.as_ref().and_then(|words| words.after.as_ref());
            let taken = after.map(|after| TakenBack::new(id, after, now));
            self.taken_back.extend(taken);
        }
        if change.is_members_idea {
            if undone {
                self.said_no(now);
            } else {
                self.said_yes();
            }
        }
        Ok(())
    }

    /// Whether a person took a skill out so long ago that its words go.
    pub(super) fn has_past(&self, now: u64) -> bool {
        self.changes.iter().any(|change| change.is_past(now))
    }

    /// Drops all that was kept of the skills a person took out a day before
    /// `now`: their words, every version of them and where they were used.
    pub(super) fn drop_past(&mut self, now: u64) {
        let past = self.changes.iter().filter(|change| change.is_past(now));
        let past: HashSet<String> = past.map(|change| change.skill_id.clone()).collect();
        self.changes
            .retain(|change| !past.contains(&change.skill_id));
        self.last_uses.retain(|used| !past.contains(&used.skill_id));
        self.offers.retain(|offer| {
            let skill = offer.skill_id.as_ref();
            !skill.is_some_and(|skill| past.contains(skill))
        });
    }

    pub(super) fn change_view(&self, member: &str, change: &Change) -> CrewSkillChange {
        let words = change.words.as_ref();
        let (added, removed) = match words.map(|words| (&words.before, &words.after)) {
            Some((None, Some(after))) => (lines(after), Vec::new()),
            Some((Some(before), Some(after))) => {
                (new_lines(before, after), new_lines(after, before))
            }
            _ => (Vec::new(), Vec::new()),
        };
        CrewSkillChange {
            id: change.id.clone(),
            rev: change.rev,
            member_id: member.to_string(),
            skill_id: change.skill_id.clone(),
            name: change.name.clone(),
            kind: change.kind,
            added,
            removed,
            because: change.because.clone(),
            from: change.from.clone(),
            undone: change.undone,
            can_undo: self.can_flip(change),
        }
    }
}
