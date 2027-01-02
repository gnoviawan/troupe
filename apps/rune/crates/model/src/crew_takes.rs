//! What the user's computer can do for the crew. An older one names nothing of it, so what is
//! missing is off, and the app does not offer it.

use serde::Deserialize;

use crate::crew_projects::CrewProjects;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Takes {
    /// A teammate can go on with another AI in their own chat.
    #[serde(rename = "takesAnotherAi")]
    pub another_ai: bool,
    /// A teammate can be given folders ([`crate::crew_folders`]).
    #[serde(rename = "takesFolders")]
    pub folders: bool,
    /// A new topic can begin in a teammate's own chat. A group says so for itself
    /// ([`crate::crew_rooms::Room::takes_new_topic`]).
    #[serde(rename = "takesNewTopic")]
    pub new_topic: bool,
    /// A teammate can have a picture of the user's own for a face.
    #[serde(rename = "takesPictures")]
    pub pictures: bool,
    /// The whole crew can know some projects, and which those are.
    #[serde(flatten)]
    pub projects: CrewProjects,
}
