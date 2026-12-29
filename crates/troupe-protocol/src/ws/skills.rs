//! What a crew member knows how to do: its skills, what it wants to keep as
//! one, every change of them, and the commands that read and change them.
//!
//! A word that a newer host adds to a list reads as the last value of its enum
//! here, so one new word never costs an older client the list.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::CrewNoteFrom;

/// Whose words a line of a skill are. A member never changes one of the user's
/// without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewSkillLineBy {
    Member,
    #[serde(other)]
    User,
}

/// One line of a skill: a step, or something to look out for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillLine {
    pub text: String,
    pub by: CrewSkillLineBy,
}

/// The words of a skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillText {
    /// What the work is called, 1 to 60 characters.
    pub name: String,
    /// When the member uses it, 1 to 120 characters.
    pub when: String,
    /// 1 to 12, each of 1 to 240 characters.
    pub steps: Vec<CrewSkillLine>,
    /// At most 6, each of 1 to 240 characters.
    pub look_out: Vec<CrewSkillLine>,
}

/// The words of a skill as a person sends them. The host knows whose each line
/// is: one that stays as it was keeps its owner, any other is the person's.
/// Empty lines are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillFields {
    pub name: String,
    pub when: String,
    pub steps: Vec<String>,
    pub look_out: Vec<String>,
}

/// One skill in the list of a member, without its steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkill {
    pub id: String,
    /// Higher after each change of its words: the `base` of the next one.
    pub rev: u64,
    pub name: String,
    pub when: String,
    /// The member follows it.
    pub on: bool,
    /// The group it is used in and nowhere else: it was learned there, and the
    /// group keeps to itself or was deleted. A deleted one is no longer in the
    /// Crew view, and the skill is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_in: Option<String>,
    /// Where it was learned, or that a person wrote it.
    pub from: CrewNoteFrom,
    /// The member it is a copy from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_by: Option<String>,
    /// How often the member opened it.
    pub uses: u64,
    /// Epoch ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<u64>,
    /// Its file is not as the host wrote it. The words here still count until
    /// `crew_skill_file` says which ones do.
    pub file_changed: bool,
    /// The folder of its SKILL.md, below the home of the member.
    pub path: String,
}

/// The words of a skill before one of its changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillVersion {
    /// When other words took their place (epoch ms).
    pub until: u64,
    pub text: CrewSkillText,
}

/// All of one skill: the reply to `crew_skill_get`, `crew_skill_write` and
/// `crew_skill_file`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillDetail {
    pub skill: CrewSkill,
    pub text: CrewSkillText,
    /// What the user wrote when the member learned it, word for word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<String>,
    /// At most 5, the newest first.
    pub earlier: Vec<CrewSkillVersion>,
    /// What its file says. Only with `fileChanged`, and only when it can be
    /// read as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_text: Option<String>,
    /// Which bytes of its file that is, for `seen` of `crew_skill_file`. With
    /// `fileChanged`, unless something stands there that is no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_hash: Option<String>,
}

/// Why the host asks before it saves what a member wants to keep. `tooManyOn`:
/// it is a new one and as many are on as can be. `secondToday`: the member
/// learned a new one in this chat today already. `fromPhone`: what the user
/// wrote in a messenger on their phone began the work. `unseenWords`: the member
/// knows of such words that the user has not seen in Troupe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewSkillWhy {
    OwnIdea,
    YourLine,
    NewAddress,
    AfterUndo,
    PrivateGroup,
    FromPhone,
    UnseenWords,
    TooManyOn,
    SecondToday,
    #[serde(other)]
    Unknown,
}

/// What became of an offer. Only an `open` one can be answered. `gone` when the
/// skill it is about was changed or deleted meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewSkillOfferState {
    Open,
    Kept,
    Refused,
    #[serde(other)]
    Gone,
}

/// A skill, or a change of one, that a member suggests: an entry of `offers`,
/// and the reply to `crew_skill_answer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillOffer {
    pub id: String,
    /// The skill it changes. On a new one absent until it is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_id: Option<String>,
    pub text: CrewSkillText,
    /// The lines that are not in the skill it changes. Empty once it is closed,
    /// like `removed`.
    pub added: Vec<String>,
    /// The lines of that skill that would go.
    pub removed: Vec<String>,
    /// Those of `added` with an address or a number to call that the user never
    /// wrote, whatever `why` says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strange: Vec<String>,
    /// What the user wrote, word for word, when that is what it goes back to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<String>,
    pub why: CrewSkillWhy,
    pub from: CrewNoteFrom,
    pub state: CrewSkillOfferState,
    /// When it was closed (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<u64>,
}

/// One time a member opened a skill for its work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillUse {
    pub skill_id: String,
    /// What it was called then.
    pub name: String,
    pub from: CrewNoteFrom,
}

/// The skills of one member: an entry of [`CrewSkills`], and the reply to
/// `crew_skill_set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMemberSkills {
    pub member_id: String,
    /// The member may write down by itself how the user wants work done.
    pub learns: bool,
    /// The oldest first.
    pub skills: Vec<CrewSkill>,
    /// The open ones, and those that were closed in the last 30 days. The
    /// oldest first.
    pub offers: Vec<CrewSkillOffer>,
    /// At most the newest 50, the oldest of them first.
    pub last_uses: Vec<CrewSkillUse>,
    /// `true` when the host cannot read the record of its skills, or a newer
    /// Troupe wrote it: the member has skills that are not listed here, and
    /// each change is refused with `CREW_READ_ONLY`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
}

/// What a change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewSkillChangeKind {
    Learned,
    Changed,
    Deleted,
    #[serde(other)]
    Unknown,
}

/// One change of one skill: an entry of `changes` in [`CrewSkills`], and the
/// reply to `crew_skill_undo` and `crew_skill_delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillChange {
    pub id: String,
    /// Higher after each undo. Of two with one `id` the higher one counts.
    pub rev: u64,
    pub member_id: String,
    pub skill_id: String,
    /// What the skill was called after the change.
    pub name: String,
    pub kind: CrewSkillChangeKind,
    /// The lines that are new: all of them on a `learned` one. Empty on a
    /// `deleted` one, when only the order changed, and on all but the newest 20
    /// changes of a member.
    pub added: Vec<String>,
    /// The lines that went. Empty like `added`.
    pub removed: Vec<String>,
    /// What the user wrote that led to it, word for word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<String>,
    /// `by` is `user` when a person wrote, kept or deleted it.
    pub from: CrewNoteFrom,
    /// Somebody took the change back.
    pub undone: bool,
    /// `undone` can be set to the other value: the skill is as this change left
    /// it, and there is room for it.
    pub can_undo: bool,
}

/// The `skills` scope of the `crew` watch: the state, and every delta whole. A
/// member who is not named has no skills, and learns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkills {
    pub members: Vec<CrewMemberSkills>,
    /// The newest 100 of each member, the oldest first.
    pub changes: Vec<CrewSkillChange>,
}

/// Why a change of a skill was refused. The last three are about giving one:
/// `onlyInGroup` when it, or the one it would take the place of, counts in one
/// group only, `memberIsGone` when who was to get it left, and `notSaved` when
/// their skills could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewSkillRefusal {
    Missing,
    TooLong,
    TooMany,
    NotOneLine,
    MayHoldSecret,
    NameTaken,
    TooManyOn,
    Full,
    GroupIsGone,
    ChangedSince,
    OfferClosed,
    UnreadableFile,
    OnlyInGroup,
    MemberIsGone,
    NotSaved,
    #[serde(other)]
    Unknown,
}

/// The `details` of a refused skill command, with `VALIDATION_ERROR` or
/// `REVISION_CONFLICT`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillRefused {
    pub reason: CrewSkillRefusal,
    /// The field of [`CrewSkillFields`] it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// The skill that has the name, with `nameTaken`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_id: Option<String>,
    /// The skill as it is now, with `changedSince` on `crew_skill_write` and
    /// `crew_skill_file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<CrewSkillDetail>,
}

/// Payload of `crew_skill_get` and `crew_skill_delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillPayload {
    pub member_id: String,
    pub skill_id: String,
}

/// Payload of `crew_skill_write`: a person writes a new skill, or changes one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillWritePayload {
    pub member_id: String,
    /// Absent for a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_id: Option<String>,
    /// The `rev` the change was made over. Goes with `skillId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<u64>,
    pub fields: CrewSkillFields,
}

/// Payload of `crew_skill_set`: exactly one of `on` and `everywhere`, with
/// `skillId`, or `learns` without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillSetPayload {
    pub member_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Use it also outside the group in `onlyIn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub everywhere: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learns: Option<bool>,
}

/// Payload of `crew_skill_answer`: what a person says to an offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillAnswerPayload {
    pub member_id: String,
    pub offer_id: String,
    pub keep: bool,
    /// The words as the person changed them before keeping it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<CrewSkillFields>,
}

/// Payload of `crew_skill_undo`: take a change back, or put it in place again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillUndoPayload {
    /// The `id` of a [`CrewSkillChange`].
    pub change_id: String,
    pub undone: bool,
}

/// What happens where the other member has a skill with that name already.
/// `replace`: the words take the place of theirs, as a change that can be
/// undone. `both`: the new one gets another name, "Monthly invoices (from Ana)".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewSkillOnSame {
    Replace,
    Both,
}

/// Payload of `crew_skill_give`: other members get a copy of a skill. Each copy
/// is its member's own from then on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillGivePayload {
    /// Whose skill it is.
    pub member_id: String,
    pub skill_id: String,
    /// The members who get it.
    pub to: Vec<String>,
    /// Absent, nothing is given to a member who has one with that name, and the
    /// answer says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_same: Option<CrewSkillOnSame>,
}

/// What came of giving a skill to one member. `sameName`: they have one with
/// that name and other words, and nothing was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewSkillGiftState {
    Given,
    SameName,
    #[serde(other)]
    Refused,
}

/// One member's part of the reply to `crew_skill_give`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillGift {
    pub member_id: String,
    pub state: CrewSkillGiftState,
    /// Their skill: the copy, or with `sameName` the one that has the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_id: Option<String>,
    /// Whether they follow it, with `given`. One that they had before stays
    /// switched off when it was off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// The change that put the words over the ones they had, for
    /// `crew_skill_undo`. Only after a `replace`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
    /// Why they did not get it, with `refused`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<CrewSkillRefusal>,
}

/// The reply to `crew_skill_give`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillGiven {
    /// One for each member in `to`, in that order.
    pub gifts: Vec<CrewSkillGift>,
}

/// Payload of `crew_skill_file`: which words count after the file was changed
/// outside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewSkillFilePayload {
    pub member_id: String,
    pub skill_id: String,
    /// `true` takes the words of the file, `false` writes ours back.
    pub take: bool,
    /// The `fileHash` of the [`CrewSkillDetail`] the person looked at. When it
    /// is another one by now nothing is done, and the answer is `changedSince`
    /// with the skill as it is now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
}
