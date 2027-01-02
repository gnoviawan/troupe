//! Input and description of the `crew_team_propose` tool.

use rmcp::schemars;
use serde::{Deserialize, Serialize};

pub const DESCRIPTION: &str = "For Troupe Crew members only: suggest new teammates, a group, or \
both, when the user wants a team or somebody new, or a job needs people the crew does not have. \
Troupe shows one card here. Nobody is hired before the user presses it, and they may change or \
leave out anything. Suggest the whole team in one call. Nobody gets an app, a folder or a \
permission by it. Finish your reply after the call, and do not ask in words as well; you hear what \
the user decided. A refused call says why: correct it, or stop when it says so.";

/// What the agent reads when the call outlives its wait.
pub const LATE: &str = "The Troupe host did not answer in time. Call it once more with the same \
input: the same team again stays one card.";

/// Input of `crew_team_propose`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, schemars::JsonSchema)]
pub struct TeamInput {
    /// The people to hire, at most 10. Leave it out to suggest only a group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<TeamPersonInput>,
    /// A group for them. Leave it out when they need none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<TeamGroupInput>,
}

#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct TeamPersonInput {
    /// A short first name that nobody on the crew has.
    pub name: String,
    /// The job title, such as "Price research".
    pub title: String,
    /// What they do, how, and what they ask about first. It becomes their role, and the user reads
    /// all of it. At most 8000 bytes.
    pub role: String,
    /// One line for the user on why, at most 240 characters.
    pub why: String,
    /// Apps that would help, by name, at most 5. Only a wish: the user connects them later.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct TeamGroupInput {
    /// A name that no group has.
    pub name: String,
    /// What the group is for, in a sentence or two.
    pub brief: String,
    /// Who is in it: names from `people`, teammates by name or id, and "me" for yourself.
    pub members: Vec<String>,
    /// Who leads it, one of `members`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<String>,
}
