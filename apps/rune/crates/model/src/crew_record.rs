//! What this device keeps of the crew: which workspace and page it was on, and what was put away.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::crew::{CrewPage, WorkspaceMode};
use crate::workspace::GroupPlace;

/// What this device last saved of the two-workspace place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub mode: WorkspaceMode,
    #[serde(default)]
    pub crew_page: CrewPage,
    #[serde(default)]
    pub last_code_tab: Option<String>,
    #[serde(default)]
    pub detailed: bool,
    /// Device preference for Code’s Crew section, outside the sidebar layout.
    #[serde(default)]
    pub code_rail_collapsed: bool,
    /// "About this group" beside a conversation was closed on this device.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group_panel_closed: bool,
    /// The member last opened or asked on this device.
    #[serde(default)]
    pub last_member: Option<String>,
    /// The tabs of groups and of Crew's pages in Code's panes, by project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub group_tabs: BTreeMap<String, Vec<GroupPlace>>,
    /// Why the messenger did not work when Today's line about it was put away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messenger_put_away: Option<String>,
    /// The talks whose "This talk is long" was put away, and in which topic of each. A new topic
    /// can grow long again, and is then offered once more.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub long_talks_put_away: BTreeMap<String, String>,
    /// Today's "Pick projects" was put away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub projects_put_away: bool,
    /// Where [`crate::crew::State::words_left`] was saved before it had a key of its own. Only read.
    #[serde(default, skip_serializing)]
    pub words_left: BTreeMap<String, String>,
}
