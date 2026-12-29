//! Where the tabs of Crew's groups and pages stand in a project's panes. The workspace record does
//! not keep them: that record is shared, and Crew's data stays out of it. This device's Crew place
//! keeps them instead, by pane id, and they go back into the panes once both are read.

use serde::{Deserialize, Serialize};

use super::tree::{find_leaf, leaves, pane_of_tab, resolve_leaf_id, update_leaf};
use super::{CrewTab, Leaf, PaneNode, State, Tab};

/// One of Crew's tabs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupPlace {
    pub tab: Tab,
    pub pane: String,
    /// Its place among the pane's tabs.
    #[serde(default)]
    pub at: usize,
    /// The pane shows it.
    #[serde(default)]
    pub active: bool,
}

/// The group a tab shows, if it shows one.
#[must_use]
pub fn group_of(tab: &Tab) -> Option<&str> {
    match tab {
        Tab::CrewGroup { group_id, .. } => Some(group_id),
        _ => None,
    }
}

/// The page of Crew a tab shows, if it shows one.
#[must_use]
pub fn page_of(tab: &Tab) -> Option<&CrewTab> {
    match tab {
        Tab::CrewPage { page, .. } => Some(page),
        _ => None,
    }
}

#[must_use]
pub fn group_places(root: &PaneNode) -> Vec<GroupPlace> {
    let mut out = Vec::new();
    for leaf in leaves(root) {
        for (at, tab) in leaf.tabs.iter().enumerate() {
            if group_of(tab).is_some() || page_of(tab).is_some() {
                let active = leaf.active_tab_id.as_deref() == Some(tab.id());
                out.push(GroupPlace {
                    tab: tab.clone(),
                    pane: leaf.id.clone(),
                    at,
                    active,
                });
            }
        }
    }
    out
}

/// Put the tabs back in the visible tree. One that is open already stays where it is, and one
/// whose pane is gone goes to the active pane.
pub(super) fn restore(state: &mut State, places: &[GroupPlace]) {
    // From the left, so each one finds the tabs that stood before it.
    let mut places: Vec<&GroupPlace> = places.iter().collect();
    places.sort_by_key(|place| place.at);
    for place in places {
        let id = place.tab.id().to_owned();
        if pane_of_tab(&state.tree.root, &id).is_some() {
            continue;
        }
        let lost = find_leaf(&state.tree.root, &place.pane).is_none();
        let wanted = if lost {
            &state.tree.active_pane_id
        } else {
            &place.pane
        };
        let pane = resolve_leaf_id(&state.tree.root, Some(wanted));
        state.tree.root = update_leaf(&state.tree.root, &pane, &mut |leaf| {
            let mut tabs = leaf.tabs.clone();
            tabs.insert(place.at.min(tabs.len()), place.tab.clone());
            // A tab that lost its pane takes nobody's place.
            let shows = place.active && !lost || leaf.active_tab_id.is_none();
            let active_tab_id = if shows {
                Some(id.clone())
            } else {
                leaf.active_tab_id.clone()
            };
            Leaf {
                id: leaf.id.clone(),
                tabs,
                active_tab_id,
            }
        });
    }
}
