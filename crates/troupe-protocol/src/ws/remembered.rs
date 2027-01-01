//! What changed in the notes of the crew members, where each change came from,
//! and the command that takes one back.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::CrewPlace;

/// Who changed a note, as far as the host can tell: the member, in the chat
/// that is named beside it, or a person on the page with the notes. `unclear`
/// when two chats of the member worked in the same moment; only the time is
/// known then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewNoteBy {
    Member,
    User,
    Unclear,
}

/// Where and when a note was written, changed or removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewNoteFrom {
    pub by: CrewNoteBy,
    /// Epoch ms.
    pub at: u64,
    /// The chat of the member that did it. Only with `by: "member"`, like all
    /// below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// The turn of that chat, or the newest one before it when the agent went
    /// on by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The earlier turn whose work `turnId` goes on with, when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goes_on_with: Option<String>,
    /// What that chat is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CrewPlace>,
}

/// What happened to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewRememberedKind {
    Added,
    Changed,
    Removed,
}

/// One change of one note of a member: an entry of `changes` in the
/// `remembered` scope of the `crew` watch, and the reply to
/// `crew_remembered_set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewRemembered {
    pub id: String,
    /// Higher for each later change of any entry. Of two with one `id` the
    /// higher one counts.
    pub rev: u64,
    pub member_id: String,
    pub kind: CrewRememberedKind,
    /// The words of the note, or those it had when it was removed. Absent when
    /// they look like a secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// What a changed note said before. Absent like `text`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// The note looks like a password or a key.
    pub secret: bool,
    pub from: CrewNoteFrom,
    /// The groups that keep the note to themselves, as it stands after the
    /// change: it is told only in the one that is there, and nowhere when that
    /// one is gone or there are two. Absent for a note that counts everywhere,
    /// and from older hosts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_in: Vec<String>,
    /// Somebody took the change back.
    pub undone: bool,
    /// The host still has what it takes to set `undone` to the other value. It
    /// never saves the words of a note that looks like a secret, so they are
    /// gone once it restarted.
    pub can_undo: bool,
}

/// Payload of `crew_remembered_set`: take a change back, or put it in place
/// again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewRememberedSetPayload {
    /// The `id` of a [`CrewRemembered`].
    pub change_id: String,
    pub undone: bool,
}
