//! A team that a teammate suggests in a chat: people to hire, a group for them,
//! or both. Nobody is hired before a person says yes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::CrewNoteFrom;

/// Someone to hire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewTeamPerson {
    /// Names the person within the proposal. It stays when the name changes.
    pub key: String,
    pub name: String,
    /// The job title.
    pub title: String,
    /// What the person does: the whole text that becomes their role. An AI wrote
    /// it, and the user reads all of it before the press. Empty once the proposal
    /// was answered.
    pub role: String,
    /// One line on why, in the words of who suggests it.
    pub why: String,
    /// Apps that would help. Only words: nobody gets an app by the press.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    /// The member that was hired. Someone without it in a team that was made was
    /// left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_id: Option<String>,
}

/// Someone in the group of a team.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CrewTeamSeat {
    /// One of the people of the proposal, by `key`.
    Person { key: String },
    /// A member that is on the crew, by id.
    Member { id: String },
}

/// The group of a team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewTeamGroup {
    pub name: String,
    /// What the group is for.
    pub brief: String,
    pub members: Vec<CrewTeamSeat>,
    /// One of `members`. Without it nobody leads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<CrewTeamSeat>,
    /// The group that was made. A team that was made without it left the group
    /// out. An answer does not send it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
}

/// What became of a proposal: `open` waits for a person. With `making` a person
/// said yes and something is still `missing`; the same press goes on with it.
/// `replaced` by another one that the same teammate suggested since.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewTeamState {
    Open,
    Making,
    Made,
    Refused,
    Replaced,
    #[serde(other)]
    Unknown,
}

/// A team that a teammate suggested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewTeamProposal {
    pub id: String,
    /// Who suggested it.
    pub member_id: String,
    /// The chat and the turn that the card stands under.
    pub from: CrewNoteFrom,
    pub state: CrewTeamState,
    pub people: Vec<CrewTeamPerson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<CrewTeamGroup>,
    /// The people, by `key`, that are on the crew and whose role could not be
    /// saved yet. Only with `making`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// When it was answered or replaced (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<u64>,
}

/// The `teams` scope of the `crew` watch: its state and every delta hold all
/// proposals that are kept, the oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewTeams {
    pub proposals: Vec<CrewTeamProposal>,
}

/// Someone to hire, as the card showed them at the press.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewTeamHire {
    /// Of one of the people of the proposal.
    pub key: String,
    pub name: String,
    pub title: String,
    pub role: String,
    /// The face, as `avatar` of a member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

/// `crew_team_answer` payload. The reply is the [`CrewTeamProposal`] as it is
/// then. The same answer again changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewTeamAnswerPayload {
    pub proposal_id: String,
    /// `false` refuses all of it, and the rest is not read.
    pub yes: bool,
    /// Who is hired. Someone who is not here is left out, and has no seat in the
    /// group either.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<CrewTeamHire>,
    /// The group that is made. Without it none is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<CrewTeamGroup>,
}

/// Why nothing was made. `nameTaken`: somebody on the crew, or another one of
/// these people, has the name of `person`. `groupNameTaken`: a group has the
/// name. `crewFull`: there is room for `room` more people. `tooManyGroups`: no
/// group can be added. `leadLeftOut`: who leads the group is not in it.
/// `memberGone`: `memberId`, who was to be in the group, left the crew.
/// `emptyGroup`: nobody would be in the group. `nothing`: there is nobody to hire
/// and no group to make. `closed`: it was answered otherwise before, or replaced,
/// and `current` says how.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewTeamRefusal {
    NameTaken,
    GroupNameTaken,
    CrewFull,
    TooManyGroups,
    LeadLeftOut,
    MemberGone,
    EmptyGroup,
    Nothing,
    Closed,
    #[serde(other)]
    Unknown,
}

/// `err.details` of a refused `crew_team_answer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewTeamRefused {
    pub reason: CrewTeamRefusal,
    /// Whom it is about, by `key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Box<CrewTeamProposal>>,
}
