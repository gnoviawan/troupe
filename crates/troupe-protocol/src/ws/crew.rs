//! Whose chat a crew member's session is: the place it is for, the member's
//! chats in the Crew view, and the ones a member who was let go left behind.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What one chat of a crew member is for. It never changes for a chat. A
/// client leaves out a chat whose `kind` it does not know.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CrewPlace {
    /// The member's own chat with the user: its `chatId`.
    #[default]
    Personal,
    /// The member's work in the group `id`.
    Group { id: String },
    /// What the members hand to it outside a group.
    Teammates,
    /// What the member looks for by itself.
    Initiative,
}

impl CrewPlace {
    #[must_use]
    pub fn is_personal(&self) -> bool {
        *self == Self::Personal
    }

    /// The group the chat is for, if it is for one.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        match self {
            Self::Group { id } => Some(id),
            Self::Personal | Self::Teammates | Self::Initiative => None,
        }
    }
}

/// One chat of a member on the crew: an entry of a member's `chats` in the
/// Crew view. Only this list names a chat that is not the personal one; no
/// chat list does. Older hosts send no `chats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMemberChat {
    pub chat_id: String,
    pub place: CrewPlace,
    /// The chat takes no new turn: the member left the group, or its agent
    /// changed. It can still be read, and a turn that began before goes on.
    pub ended: bool,
    /// The user began a new topic after this chat, so the talk goes on under
    /// the line "New topic" in the chat that took its place. Only on a chat
    /// that `ended`. Left out when not, and by older hosts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_topic: bool,
    /// The talk is long: half of what its AI can hold is in use, the AI had to
    /// cut it down, or the user wrote 60 messages. Only on the personal chat
    /// the member has now. Left out when not, and by older hosts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_long: bool,
}

/// A chat of a member who was let go: an entry of `retainedChats` in the Crew
/// view. The personal one is listed as a quick chat; the others are in no
/// chat list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewRetainedChat {
    pub chat_id: String,
    pub member_id: String,
    /// The parked folder's name, `null` when the member had none.
    pub home: Option<String>,
    /// Older hosts send none: then it is the personal chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CrewPlace>,
    /// The member's name when it was let go. Absent for a member an older
    /// host let go; the chat's own title says it then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The member's `avatar` when it was let go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// The mark of the member's own picture when it was let go
    /// (`crew_picture_get`). Absent when it had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// When the member was let go (epoch ms). Absent when nothing tells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_at: Option<u64>,
}
