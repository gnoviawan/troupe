//! What a crew member was told in its own chat of its work in its others.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What the host told the agent of a crew member, with a turn in the member's
/// own chat, of what it did in its other chats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromptKnows {
    /// Where the finished work was done, the newest first. Empty when the text
    /// only says what goes on now.
    pub places: Vec<PromptKnowsPlace>,
    /// What the agent read, word for word.
    pub text: String,
}

/// The finished work of one place that a member was told of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromptKnowsPlace {
    /// Only on work in a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    /// The name of the group, or else of the teammate who asked. Absent when
    /// no teammate did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How many pieces of work, also those the text only counts.
    pub count: u32,
    /// When the first of them was done (epoch ms).
    pub since: u64,
}
