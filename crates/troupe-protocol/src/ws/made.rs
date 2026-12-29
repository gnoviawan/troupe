//! The files that stand under an answer of a crew member, and how they fare
//! later.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::CrewNoteFrom;

/// What a file is, by its bytes and not only by its name. `folder` is one row
/// for many files in one folder, `list` one for those that got no row of their
/// own ("8 more"). `drawing` is SVG, which a client never draws, and `program`
/// is never opened. A client shows a word it does not know as `other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewMadeKind {
    Pdf,
    Picture,
    Drawing,
    Table,
    Document,
    Slides,
    Text,
    Page,
    Video,
    Sound,
    Packed,
    Program,
    Folder,
    List,
    #[serde(other)]
    Other,
}

/// How the file fares since the answer. `here`: it is what the answer made.
/// `changed`: something else is there by now. `gone`: it is no longer there.
/// `away`: the computer cannot reach it now, such as on a disk that was taken
/// out; it may come back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrewMadeState {
    Here,
    Changed,
    Gone,
    #[serde(other)]
    Away,
}

/// One row under an answer: an entry of `files` in the `made` scope of the
/// `crew` watch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMadeFile {
    pub id: String,
    /// Higher for each later change of any row. Of two with one `id` the higher
    /// one counts.
    pub rev: u64,
    pub member_id: String,
    /// The chat and the turn whose answer it stands under, and when that was.
    pub from: CrewNoteFrom,
    /// The group it was made for, while that keeps to itself: the row is shown
    /// only there. Absent for one that may be shown everywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_in: Vec<String>,
    /// What it is called now. Empty for a `list`.
    pub name: String,
    /// What it was called in the answer, when it has another name now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was_name: Option<String>,
    pub kind: CrewMadeKind,
    /// `false` when it is called something that it is not.
    pub fits: bool,
    /// It was there before the turn, which changed it. When the host cannot
    /// tell, this is `false` and the client says neither.
    pub edited: bool,
    /// In bytes, of what `mark` stands for. Of a `folder` and a `list` all its
    /// files, as the answer left them.
    pub size: u64,
    /// How many files a `folder` or a `list` stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// Where it is on the computer, to show it in the file manager there. No
    /// request takes a path back. Absent for a `list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// It is not in the member's own folder.
    pub elsewhere: bool,
    pub state: CrewMadeState,
    /// The member whose later answer changed it, with `changed`. Absent when
    /// nobody knows who did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_by: Option<String>,
    /// Stands for the very bytes that are there now, as the host last saw them.
    /// `GET /fs/made-file` hands out nothing else. After a `changed` it is that
    /// of the new file.
    pub mark: String,
}

/// The host looked at what a turn made. It comes once for each turn of a
/// member, also when nothing was made or the look failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMadeLooked {
    pub chat_id: String,
    /// Absent for a turn without an id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

/// The `made` scope of the `crew` watch. As a state: the newest rows, the
/// oldest of them first, and the turns that were looked at last. As a delta:
/// only what is new or changed. The rows of a turn come with its `looked` in one
/// delta, unless the look took too long.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMade {
    pub files: Vec<CrewMadeFile>,
    pub looked: Vec<CrewMadeLooked>,
    /// The ids of rows that went with their group. Only in a delta.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

/// One file of a `folder` or a `list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMadeItem {
    /// What `GET /fs/made-file` takes as `item`.
    pub item: u32,
    pub name: String,
    /// Where it is on the computer, as in [`CrewMadeFile`].
    pub path: String,
    pub kind: CrewMadeKind,
    pub fits: bool,
    pub size: u64,
    pub state: CrewMadeState,
    pub mark: String,
}

/// What `GET /fs/made-file` answers for a `folder` or a `list` without `item`:
/// its files as they are at this moment, the first 100.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewMadeItems {
    /// All of them, also those that are not in `items`.
    pub count: u32,
    pub items: Vec<CrewMadeItem>,
}
