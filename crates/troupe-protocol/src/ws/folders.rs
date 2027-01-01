//! The folders a person gave a member to work in, and the two requests that
//! change them. Also the one that says which projects the whole crew knows.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One of the folders a member was given to work in: an entry of `folders` of a
/// member in the Crew view, in the order they were added.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewFolder {
    pub id: String,
    /// Where it really is: absolute, and past every link that led there.
    pub path: String,
    /// What to call it on a screen, in one line.
    pub name: String,
    /// Epoch ms.
    pub added_at: u64,
    /// It is not there right now, or cannot be opened. It stays the member's,
    /// and the field goes by itself once the folder is there again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

/// Payload of `crew_folder_add`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewFolderAddPayload {
    pub member_id: String,
    /// The folder the person picked: absolute, on the host's computer.
    pub path: String,
    /// The `id` of a folder of the member whose place this one takes, for one
    /// that is no longer where it was. It also works with five of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<String>,
}

/// Payload of `crew_folder_remove`: a folder is no longer the member's, or it
/// is again. Nothing on the disk is touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewFolderRemovePayload {
    pub member_id: String,
    pub folder_id: String,
    /// Puts a folder back that was taken away: the same id and date, at the
    /// place it had. The host knows them until it ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undone: bool,
}

/// The reply to `crew_folder_add` and `crew_folder_remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewFolders {
    pub member_id: String,
    /// All folders of the member, as they are now.
    pub folders: Vec<CrewFolder>,
    /// The one that was added or put back. A folder the member had already
    /// keeps its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
}

/// Payload of `crew_projects_set`: the projects everybody in the crew knows
/// from then on, instead of all it had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewProjectsSetPayload {
    /// Project ids, in the order the person picked them. At most 12.
    pub projects: Vec<String>,
}

/// The reply to `crew_projects_set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewProjects {
    /// The project ids as they are now, each once.
    pub projects: Vec<String>,
}

impl fmt::Debug for CrewFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrewFolder")
            .field("id", &self.id)
            .field("missing", &self.missing)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for CrewFolderAddPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrewFolderAddPayload")
            .field("member_id", &self.member_id)
            .field("instead_of", &self.instead_of)
            .finish_non_exhaustive()
    }
}
