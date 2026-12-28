//! Input and description of the `crew_until_done` tool.

use rmcp::schemars;
use serde::{Deserialize, Serialize};

/// Whether agents are told of the tool and have it. Off until the rounds and
/// the card of a job are there: an offer nobody can press only confuses.
pub const IS_ON: bool = false;

pub const DESCRIPTION: &str = "For Troupe Crew members only: go on with a job over several rounds \
until it is done. Call it when you end your reply and parts of the job are missing, and again in \
every round. List all parts each time, the finished ones too, with a proof the user can check: a \
file you made, a link you opened, or where it is in your reply. Never call a part done that you did \
not finish or could not check. Troupe starts the next round; finish your reply after the call. A \
refused call says why; do not repeat it.";

/// What the agent reads when the call outlives its wait.
pub const LATE: &str = "The Troupe host did not answer in time. Call it once more with the same \
input: a second call in one reply only replaces the first.";

/// Input of `crew_until_done`.
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct UntilDoneInput {
    /// The job in one line, at most 120 characters. The user sees it.
    pub goal: String,
    /// How many there must be, when the job names a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    /// All parts, at most 20. Name a part with the same words each time.
    pub parts: Vec<UntilDonePartInput>,
    pub next: UntilDoneNext,
    /// One sentence for the user, for ask_user, wait and cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// For wait: in how many minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_again_in: Option<u32>,
    /// The user's exact words from this message that ask for it. Only to start, change or stop
    /// a job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_said: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
pub struct UntilDonePartInput {
    /// At most 200 characters.
    pub text: String,
    pub done: bool,
    /// Only the path of a file in your home folder, or the links, or where it is in your reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UntilDoneNext {
    GoOn,
    Done,
    AskUser,
    Wait,
    Cannot,
    UserStopped,
}
