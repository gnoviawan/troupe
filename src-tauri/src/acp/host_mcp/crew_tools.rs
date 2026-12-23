//! Input and description of the `crew_hand_off` tool.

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
