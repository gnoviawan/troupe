//! What one member knows how to do: its skills, what it wants to keep as one,
//! and what a change must pass before it is saved.

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{
    CrewMemberSkills, CrewNoteBy, CrewNoteFrom, CrewPlace, CrewSkill, CrewSkillFields,
    CrewSkillLine, CrewSkillLineBy, CrewSkillOffer, CrewSkillOfferState, CrewSkillRefusal,
    CrewSkillText, CrewSkillUse, CrewSkillVersion, CrewSkillWhy,
};

use super::change::{lines, new_lines, Change, Origin};
use super::{file, SkillError};
use crate::crew::private::Groups;
use crate::crew::secrets::contains_secret;
use crate::crew::CrewState;

/// To be raised also when `CrewPlace` or `CrewNoteBy` gets a word: an older
/// Troupe cannot read a new one, and would take the record for a broken one.
pub(super) const VERSION: u32 = 1;
/// The skills one member can have, and how many of them can be on.
pub const MAX_SKILLS: usize = 60;
pub const MAX_ON: usize = 20;
pub(super) const MAX_NAME: usize = 60;
const MAX_WHEN: usize = 120;
const MAX_LINE: usize = 240;
const MAX_STEPS: usize = 12;
const MAX_LOOK_OUT: usize = 6;
/// The versions a skill keeps besides the one it has.
const MAX_EARLIER: usize = 5;
const MAX_OFFERS: usize = 50;
const MAX_CHANGES: usize = 100;
/// The newest changes keep their words, so only they can be taken back.
const MAX_CHANGES_WITH_WORDS: usize = 20;
const MAX_LAST_USES: usize = 50;
/// How long a closed offer is told, how long the member asks before it makes
/// again what a person took back, and before it saves anything after two noes
/// in a row.
pub(super) const A_WHILE_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// The record of one member, `crew-skills/<member-id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub(super) schema_version: u32,
    /// The member's `createdAt`: which hire of the id has the skills.
    pub(super) hire: u64,
    /// The member may write down by itself how work is done.
    pub learns: bool,
    /// How often in a row the user took back or refused what the member learned.
    pub noes: u32,
    /// After two of them: until when it asks before it saves, and suggests
    /// nothing by itself.
    pub asks_until: Option<u64>,
    /// The `rev` of the newest change of a change.
    pub(super) rev: u64,
    pub skills: Vec<Skill>,
    pub offers: Vec<CrewSkillOffer>,
    pub changes: Vec<Change>,
    /// The new skills that a person took back.
    #[serde(default)]
    pub(super) taken_back: Vec<super::similar::TakenBack>,
    /// The newest last.
    pub last_uses: Vec<CrewSkillUse>,
}

/// One skill as it is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub id: String,
    /// The name of its folder. Empty until [`file`] found a free one.
    pub(super) slug: String,
    pub rev: u64,
    pub text: CrewSkillText,
    pub on: bool,
    /// See [`Book::judge`].
    pub only_in: Option<String>,
    /// A person said that it counts outside its group too.
    pub(super) everywhere: bool,
    pub from: CrewNoteFrom,
    pub because: Option<String>,
    /// A person gave it the name it has, or said when it is used. Of a skill
    /// that a person wrote both are theirs without that.
    #[serde(default)]
    pub(super) named_by_user: bool,
    #[serde(default)]
    pub(super) when_by_user: bool,
    pub given_by: Option<String>,
    pub uses: u64,
    pub last_used_at: Option<u64>,
    /// The newest first.
    pub earlier: Vec<CrewSkillVersion>,
    /// What its file held when the host last wrote it. `None` when nobody knows
    /// who wrote it.
    pub(super) file_hash: Option<String>,
    #[serde(skip)]
    pub file_changed: bool,
}

/// What is to become a skill, or a change of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The skill it changes; `None` for a new one.
    pub skill_id: Option<String>,
    pub text: CrewSkillText,
    /// The user's own words that led to it.
    pub because: Option<String>,
    /// Where it was learned, and when: `at` is now.
    pub from: CrewNoteFrom,
}

impl Skill {
    /// Until [`Book::judge`] knows better it counts only in the group it was
    /// learned in: that group may be gone by now, and may have kept to itself.
    pub(super) fn new(text: CrewSkillText, from: CrewNoteFrom, because: Option<String>) -> Self {
        let group = from.place.as_ref().and_then(CrewPlace::group);
        let only_in = group.map(str::to_string);
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            slug: String::new(),
            rev: 1,
            text,
            on: true,
            only_in,
            everywhere: false,
            from,
            because,
            named_by_user: false,
            when_by_user: false,
            given_by: None,
            uses: 0,
            last_used_at: None,
            earlier: Vec::new(),
            file_hash: None,
            file_changed: false,
        }
    }

    /// A person changed `before` to what it says now.
    fn was_edited(&mut self, before: &CrewSkillText) {
        self.named_by_user |= self.text.name != before.name;
        self.when_by_user |= self.text.when != before.when;
    }

    pub(super) fn change_to(&mut self, text: CrewSkillText, now: u64) {
        let text = std::mem::replace(&mut self.text, text);
        self.earlier
            .insert(0, CrewSkillVersion { until: now, text });
        self.earlier.truncate(MAX_EARLIER);
        self.rev += 1;
    }

    /// Says that it comes from `origin`, which then has where it came from.
    pub(super) fn swap_origin(&mut self, origin: &mut Origin) {
        std::mem::swap(&mut self.from, &mut origin.from);
        std::mem::swap(&mut self.because, &mut origin.because);
        std::mem::swap(&mut self.given_by, &mut origin.given_by);
    }

    pub(super) fn view(&self) -> CrewSkill {
        CrewSkill {
            id: self.id.clone(),
            rev: self.rev,
            name: self.text.name.clone(),
            when: self.text.when.clone(),
            on: self.on,
            only_in: self.only_in.clone(),
            from: self.from.clone(),
            given_by: self.given_by.clone(),
            uses: self.uses,
            last_used_at: self.last_used_at,
            file_changed: self.file_changed,
            path: format!("{}/{}", file::SKILLS_DIR, self.slug),
        }
    }

    /// The groups it was learned in, as [`Groups`] wants them.
    pub(super) fn learned_in(&self) -> Vec<String> {
        let group = self.from.place.as_ref().and_then(CrewPlace::group);
        let group = group.filter(|_| !self.everywhere);
        group.map(str::to_string).into_iter().collect()
    }

    /// Where it counts, by the one rule for whatever a member learns. When the
    /// group it is kept to is deleted, nobody can say any more that it counts
    /// elsewhere, so it goes off. A crew that may miss some names no group as
    /// gone.
    fn judge(&mut self, crew: &CrewState, groups: &Groups, names_everybody: bool) {
        self.only_in = groups.keeping(&self.learned_in()).pop();
        let group = self.only_in.as_deref();
        if names_everybody && group.is_some_and(|id| crew.group(id).is_none()) {
            self.on = false;
        }
    }
}

impl Book {
    #[must_use]
    pub(super) fn new(hire: u64) -> Self {
        Self {
            schema_version: VERSION,
            hire,
            learns: true,
            noes: 0,
            asks_until: None,
            rev: 0,
            skills: Vec::new(),
            offers: Vec::new(),
            changes: Vec::new(),
            taken_back: Vec::new(),
            last_uses: Vec::new(),
        }
    }

    pub fn skill(&self, id: &str) -> Result<&Skill, SkillError> {
        let mut skills = self.skills.iter();
        let found = skills.find(|skill| skill.id == id);
        found.ok_or(SkillError::Unknown("skill"))
    }

    pub(super) fn skill_mut(&mut self, id: &str) -> Result<&mut Skill, SkillError> {
        let mut skills = self.skills.iter_mut();
        let found = skills.find(|skill| skill.id == id);
        found.ok_or(SkillError::Unknown("skill"))
    }

    #[must_use]
    pub fn count_on(&self) -> usize {
        self.skills.iter().filter(|skill| skill.on).count()
    }

    /// The skill called `name`, other than `but`.
    #[must_use]
    pub fn named(&self, name: &str, but: Option<&str>) -> Option<&Skill> {
        let name = name.to_lowercase();
        let mut others = self
            .skills
            .iter()
            .filter(|skill| Some(skill.id.as_str()) != but);
        others.find(|skill| skill.text.name.to_lowercase() == name)
    }

    /// Makes `draft` the words of its skill, or a new skill that is on. `by`
    /// says who did that and when. Answers the id of the skill.
    pub(super) fn put(&mut self, draft: Draft, by: CrewNoteFrom) -> Result<String, SkillError> {
        let text = checked(draft.text)?;
        if let Some(other) = self.named(&text.name, draft.skill_id.as_deref()) {
            return Err(SkillError::name_taken(&other.id));
        }
        let now = by.at;
        let is_members_idea = draft.from.by == CrewNoteBy::Member;
        let (skill_id, before) = if let Some(id) = draft.skill_id {
            let skill = self.skill_mut(&id)?;
            if skill.text == text {
                return Ok(id);
            }
            let before = skill.text.clone();
            skill.change_to(text.clone(), now);
            if draft.from.by == CrewNoteBy::User {
                skill.was_edited(&before);
            }
            (id, Some(before))
        } else {
            if self.skills.len() >= MAX_SKILLS {
                return Err(SkillError::refused(CrewSkillRefusal::Full));
            }
            if self.count_on() >= MAX_ON {
                return Err(SkillError::refused(CrewSkillRefusal::TooManyOn));
            }
            let skill = Skill::new(text.clone(), draft.from, draft.because.clone());
            let id = skill.id.clone();
            self.skills.push(skill);
            (id, None)
        };
        self.close_offers(&skill_id, now);
        self.close_new_offers(&text.name, now);
        let change = Change::of_words(&skill_id, before, text, by);
        self.add_change(Change {
            because: draft.because,
            is_members_idea,
            ..change
        });
        Ok(skill_id)
    }

    pub(super) fn add_change(&mut self, change: Change) -> String {
        self.rev += 1;
        let id = change.id.clone();
        let rev = self.rev;
        self.changes.push(Change { rev, ..change });
        id
    }

    /// Lets `draft` wait for the user's yes, in the place of what waited for
    /// the same skill. Answers the id of the offer.
    pub(super) fn offer(
        &mut self,
        draft: Draft,
        why: CrewSkillWhy,
        strange: Vec<String>,
    ) -> Result<String, SkillError> {
        let text = checked(draft.text)?;
        let (added, removed) = if let Some(skill_id) = &draft.skill_id {
            let now = &self.skill(skill_id)?.text;
            (new_lines(now, &text), new_lines(&text, now))
        } else {
            (lines(&text), Vec::new())
        };
        match &draft.skill_id {
            Some(skill_id) => self.close_offers(skill_id, draft.from.at),
            None => self.close_new_offers(&text.name, draft.from.at),
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.offers.push(CrewSkillOffer {
            id: id.clone(),
            skill_id: draft.skill_id,
            text,
            added,
            removed,
            strange,
            because: draft.because,
            why,
            from: draft.from,
            state: CrewSkillOfferState::Open,
            closed_at: None,
        });
        Ok(id)
    }

    /// What a person says to an offer. The skill is as `fields` say when the
    /// person changed the words first.
    pub(super) fn answer(
        &mut self,
        offer_id: &str,
        keep: bool,
        fields: Option<CrewSkillFields>,
        by: CrewNoteFrom,
    ) -> Result<(), SkillError> {
        let found = self.offers.iter().position(|offer| offer.id == offer_id);
        let at = found.ok_or(SkillError::Unknown("offer"))?;
        let offer = self.offers[at].clone();
        let state = if keep {
            CrewSkillOfferState::Kept
        } else {
            CrewSkillOfferState::Refused
        };
        if offer.state == state {
            return Ok(());
        }
        if offer.state != CrewSkillOfferState::Open {
            return Err(SkillError::refused(CrewSkillRefusal::OfferClosed));
        }
        let now = by.at;
        let mut skill_id = offer.skill_id.clone();
        if keep {
            let text = match fields {
                Some(fields) => written(fields, Some(&offer.text)),
                None => offer.text.clone(),
            };
            let draft = Draft {
                skill_id: offer.skill_id,
                text,
                because: offer.because,
                from: offer.from,
            };
            let id = self.put(draft, by)?;
            self.skill_mut(&id)?.was_edited(&offer.text);
            skill_id = Some(id);
            self.said_yes();
        } else {
            self.said_no(now);
        }
        let offer = &mut self.offers[at];
        offer.skill_id = skill_id;
        close(offer, state, now);
        Ok(())
    }

    /// The skill is not what the open offers about it were made over.
    pub(super) fn close_offers(&mut self, skill_id: &str, now: u64) {
        for offer in &mut self.offers {
            let is_open = offer.state == CrewSkillOfferState::Open;
            if is_open && offer.skill_id.as_deref() == Some(skill_id) {
                close(offer, CrewSkillOfferState::Gone, now);
            }
        }
    }

    /// Another skill, or offer of one, is called `name` now.
    fn close_new_offers(&mut self, name: &str, now: u64) {
        let name = name.to_lowercase();
        for offer in &mut self.offers {
            let is_open = offer.state == CrewSkillOfferState::Open && offer.skill_id.is_none();
            if is_open && offer.text.name.to_lowercase() == name {
                close(offer, CrewSkillOfferState::Gone, now);
            }
        }
    }

    pub(super) fn said_no(&mut self, now: u64) {
        self.noes += 1;
        if self.noes >= 2 {
            self.asks_until = Some(now + A_WHILE_MS);
        }
    }

    pub(super) fn said_yes(&mut self) {
        self.noes = 0;
        self.asks_until = None;
    }

    /// Says of each skill where it counts, also of those that an undo can bring
    /// back.
    pub(super) fn judge(&mut self, crew: &CrewState, groups: &Groups, names_everybody: bool) {
        let words = self.changes.iter_mut().flat_map(|change| &mut change.words);
        let aside = words.flat_map(|words| &mut words.aside);
        for skill in self.skills.iter_mut().chain(aside) {
            skill.judge(crew, groups, names_everybody);
        }
    }

    pub(super) fn prune(&mut self, now: u64) {
        let is_told = |at: u64| at.saturating_add(A_WHILE_MS) > now;
        self.offers
            .retain(|offer| offer.closed_at.is_none_or(is_told));
        self.taken_back.retain(|taken| is_told(taken.at));
        // One that waits still wants its answer.
        let mut too_many = self.offers.len().saturating_sub(MAX_OFFERS);
        self.offers.retain(|offer| {
            let goes = too_many > 0 && offer.state != CrewSkillOfferState::Open;
            too_many -= usize::from(goes);
            !goes
        });
        keep_newest(&mut self.changes, MAX_CHANGES);
        keep_newest(&mut self.last_uses, MAX_LAST_USES);
        let older = self.changes.len().saturating_sub(MAX_CHANGES_WITH_WORDS);
        for change in &mut self.changes[..older] {
            change.words = None;
        }
    }

    pub(super) fn view(&self, member: &str) -> CrewMemberSkills {
        CrewMemberSkills {
            member_id: member.to_string(),
            learns: self.learns,
            skills: self.skills.iter().map(Skill::view).collect(),
            offers: self.offers.clone(),
            last_uses: self.last_uses.clone(),
            read_only: None,
        }
    }
}

/// `text` still says all of it.
fn close(offer: &mut CrewSkillOffer, state: CrewSkillOfferState, now: u64) {
    offer.state = state;
    offer.closed_at = Some(now);
    offer.added.clear();
    offer.removed.clear();
    offer.strange.clear();
}

fn keep_newest<T>(list: &mut Vec<T>, most: usize) {
    list.drain(..list.len().saturating_sub(most));
}

/// `fields` as a person sent them over `old`: a line that stays keeps its
/// owner, any other is the person's.
pub(super) fn written(fields: CrewSkillFields, old: Option<&CrewSkillText>) -> CrewSkillText {
    let owned = |new: Vec<String>, old: &[CrewSkillLine]| {
        let line = |text: String| {
            let text = text.trim().to_string();
            let same = old.iter().find(|line| line.text == text);
            let by = same.map_or(CrewSkillLineBy::User, |line| line.by);
            CrewSkillLine { text, by }
        };
        new.into_iter().map(line).collect()
    };
    CrewSkillText {
        name: fields.name,
        when: fields.when,
        steps: owned(
            fields.steps,
            old.map_or(&[][..], |old| old.steps.as_slice()),
        ),
        look_out: owned(
            fields.look_out,
            old.map_or(&[][..], |old| old.look_out.as_slice()),
        ),
    }
}

/// `text` without the space around its lines and without empty ones. Refused
/// when it is not what a skill may hold.
pub(super) fn checked(text: CrewSkillText) -> Result<CrewSkillText, SkillError> {
    let text = CrewSkillText {
        name: one_line("name", &text.name, MAX_NAME)?,
        when: one_line("when", &text.when, MAX_WHEN)?,
        steps: some_lines("steps", text.steps, MAX_STEPS)?,
        look_out: some_lines("lookOut", text.look_out, MAX_LOOK_OUT)?,
    };
    if text.steps.is_empty() {
        return Err(SkillError::field("steps", CrewSkillRefusal::Missing));
    }
    Ok(text)
}

fn one_line(field: &str, value: &str, most: usize) -> Result<String, SkillError> {
    let value = value.trim();
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    let refusal = if value.is_empty() {
        CrewSkillRefusal::Missing
    } else if value.contains(breaks) {
        CrewSkillRefusal::NotOneLine
    } else if value.chars().count() > most {
        CrewSkillRefusal::TooLong
    } else if contains_secret(value) {
        CrewSkillRefusal::MayHoldSecret
    } else {
        return Ok(value.to_string());
    };
    Err(SkillError::field(field, refusal))
}

fn some_lines(
    field: &str,
    lines: Vec<CrewSkillLine>,
    most: usize,
) -> Result<Vec<CrewSkillLine>, SkillError> {
    let mut kept = Vec::new();
    for line in lines {
        if line.text.trim().is_empty() {
            continue;
        }
        let text = one_line(field, &line.text, MAX_LINE)?;
        kept.push(CrewSkillLine { text, by: line.by });
    }
    if kept.len() > most {
        return Err(SkillError::field(field, CrewSkillRefusal::TooMany));
    }
    Ok(kept)
}
