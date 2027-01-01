//! Inputs and descriptions of the `crew_hand_off`, `crew_look_back` and
//! `crew_projects` tools.

use rmcp::schemars;
use serde::{Deserialize, Serialize};

pub const HAND_OFF_DESCRIPTION: &str = "For Troupe Crew members only: ask another member to do a \
part of your work. In a group you can ask anyone in it; in your own chat, the teammates the user \
switched on for you. Use it when the work belongs to another member's role or apps, not for \
what you can do yourself. It does not wait: finish your reply after the call, and you get the \
answer in a new turn, once everyone you asked is done. Call it once per member and job. A \
refused call says why; do not repeat it.";

/// What the agent reads when `crew_hand_off` outlives its wait.
pub const HAND_OFF_LATE: &str = "The Troupe host did not answer in time. The work may have been \
handed off: do not call it again, and say in your reply that you are not sure.";

/// Input of `crew_hand_off`.
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct HandOffInput {
    /// The member to ask: its id, or its exact name.
    pub to: String,
    /// What it is about, one line of at most 80 characters. The user sees it.
    pub title: String,
    /// The whole job, at most 8 KiB. The member does not see your chat, so
    /// give every detail it needs.
    pub message: String,
}

/// Says itself that what was found stays where it was said. The agent has the
/// description at every step, also after it compacted its session in the middle
/// of a turn and lost what the turn was told.
pub const LOOK_BACK_DESCRIPTION: &str = "For Troupe Crew members only: look up what you did and \
said before, in your chat with the user, in your groups, for teammates and on your own ideas. Use \
it before you say that you do not know or remember. It finds only your own work, and in the group \
you are in now also what others posted there. Without input it lists the newest. In a group, \
Troupe shows everyone which of your other places you looked in. The people there do not see your \
other chats: never tell in a group what was said in another place, unless the user asks for it \
in that group.";

/// What the agent reads when `crew_look_back` outlives its wait.
pub const LOOK_BACK_LATE: &str = "The Troupe host did not answer in time. Try again once, or \
answer with what you have.";

/// Input of `crew_look_back`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, schemars::JsonSchema)]
pub struct LookBackInput {
    /// Where to look: the name or id of one of your groups, or "here", "user" for your chat
    /// with the user, "teammates", or "ideas". Leave it out to look everywhere.
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Words that all have to be in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Read one in full: the id behind "turn", such as 812, c34 or c2-34. With `query`
    /// a long one begins near those words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// Only what is older than this time, as an earlier answer gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
}

pub const PROJECTS_DESCRIPTION: &str = "For Troupe Crew members only: look how the projects are \
that the user picked for you to know, as they are now. Without input it lists them: folder, \
branch, how many files changed, and the chats that wait, work or ended in the last 48 hours. With \
a project it also gives the last answer of each chat, the newest commits, the changed files and \
the automations that run. It only reads. Read a whole chat with read_chat.";

/// What the agent reads when `crew_projects` outlives its wait.
pub const PROJECTS_LATE: &str = "The Troupe host did not answer in time. Try again once, or say \
that you could not look.";

/// Input of `crew_projects`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, schemars::JsonSchema)]
pub struct ProjectsInput {
    /// The name or the id of one project, for all about it. Leave it out for a list of all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}
