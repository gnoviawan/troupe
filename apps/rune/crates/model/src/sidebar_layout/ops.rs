//! `applySidebarOp`: one change to the layout. Port of
//! `src/renderer/lib/sidebar-layout/ops.ts`. An op on an id the layout does
//! not hold, where it needs one, leaves the layout as it was.

use serde::{Deserialize, Serialize};

use super::order_key::{between, is_order_key, spread_keys};
use super::view::Arrangement;
use super::{ChatEntry, FolderEntry, GroupEntry, Keyed, Layout, ProjectEntry, SectionEntry, sort_by_key};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatBlock {
    Pinned,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FoldTarget {
    Group,
    Project,
    Folder,
    Section,
}

/// `SidebarOp`. Moves of groups, projects and folders name their neighbours
/// (`after`: the row it lands under, `before`: the row it lands above); chat
/// moves carry their neighbours' sort keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Op {
    AddGroup {
        id: String,
        name: String,
        #[serde(default)]
        color: Option<String>,
        before: Option<String>,
        after: Option<String>,
    },
    UpdateGroup {
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        color: Option<String>,
    },
    RemoveGroup {
        id: String,
    },
    MoveGroup {
        id: String,
        before: Option<String>,
        after: Option<String>,
    },
    MoveProject {
        id: String,
        group_id: Option<String>,
        before: Option<String>,
        after: Option<String>,
    },
    /// The project list's group and order edits as a whole (`SidebarArrangement`).
    ArrangeProjects {
        arrangement: Arrangement,
    },
    PlaceProjects {
        ids: Vec<String>,
    },
    ForgetProject {
        id: String,
    },
    SetPinned {
        id: String,
        pinned: bool,
        lower: Option<String>,
        upper: Option<String>,
    },
    MoveChat {
        id: String,
        to: ChatBlock,
        folder_id: Option<String>,
        lower: Option<String>,
        upper: Option<String>,
    },
    ResetChatPosition {
        id: String,
    },
    /// File a chat into a folder (it sorts there by activity and leaves Pinned), or take it out
    /// of its folder (`None`): it goes back to its place among the unpinned.
    FileChat {
        id: String,
        folder_id: Option<String>,
    },
    SetArchived {
        id: String,
        archived: bool,
        at: f64,
    },
    ForgetChat {
        id: String,
    },
    AddFolder {
        id: String,
        project_id: String,
        name: String,
        #[serde(default)]
        color: Option<String>,
        before: Option<String>,
        after: Option<String>,
    },
    UpdateFolder {
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        color: Option<String>,
    },
    RemoveFolder {
        id: String,
    },
    MoveFolder {
        id: String,
        before: Option<String>,
        after: Option<String>,
    },
    SetCollapsed {
        target: FoldTarget,
        id: String,
        collapsed: bool,
    },
    SetShowAll {
        section: String,
        show_all: bool,
    },
    /// Fold (`Some(true)`), unfold (`Some(false)`) or drop the fold (`None`: focus mode
    /// decides) of these projects' chats. A project with no entry gets one with no place.
    FoldProjects {
        ids: Vec<String>,
        collapsed: Option<bool>,
    },
    /// Turning focus mode on drops every project fold.
    SetFocusMode {
        on: bool,
    },
    /// Set the view options it names; the rest keep their value. A value at its default drops
    /// its field (and an empty `view`).
    SetView {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project_sort: Option<super::view_options::ProjectSort>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chat_sort: Option<super::view_options::ChatSort>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show: Option<super::view_options::Show>,
    },
}

/// The key for a row placed under `after` and above `before` among `siblings`
/// (sorted, the row itself left out). A neighbour that is not a sibling counts
/// as the open end; crossed bounds land the row right under `after`.
fn place<T: Keyed>(siblings: &[(&str, &T)], after: Option<&str>, before: Option<&str>) -> String {
    let key_of = |id: Option<&str>| {
        id.and_then(|id| siblings.iter().find(|(sibling, _)| *sibling == id)).map(|(_, entry)| entry.key())
    };
    let (lower, upper) = (key_of(after), key_of(before));
    match (lower, upper) {
        (Some(lower), Some(upper)) if lower >= upper => {
            let next = siblings.iter().map(|(_, entry)| entry.key()).find(|key| *key > lower);
            between(Some(lower), next)
        }
        _ => between(lower, upper),
    }
}

fn place_last<T: Keyed>(siblings: &[(&str, &T)]) -> String {
    between(siblings.last().map(|(_, entry)| entry.key()), None)
}

/// A chat key between `lower` and `upper`. A bound that is not a key counts as
/// the open end; crossed bounds land the chat right under `lower`.
fn chat_key(lower: Option<&str>, upper: Option<&str>) -> String {
    let low = lower.filter(|key| is_order_key(key));
    let high = upper.filter(|key| is_order_key(key));
    match (low, high) {
        (Some(low), Some(high)) if low >= high => between(Some(low), None),
        _ => between(low, high),
    }
}

/// Projects in no group the layout holds, by key, `except` left out.
fn ungrouped_siblings<'a>(layout: &'a Layout, except: Option<&str>) -> Vec<(&'a str, &'a ProjectEntry)> {
    sort_by_key(&layout.projects, |entry| entry.group_id.as_ref().is_none_or(|g| !layout.groups.contains_key(g)))
        .into_iter()
        .filter(|(id, _)| Some(*id) != except)
        .collect()
}

fn settle_chat(layout: &mut Layout, id: &str, entry: ChatEntry) {
    if entry.is_empty() {
        layout.chats.remove(id);
    } else {
        layout.chats.insert(id.to_string(), entry);
    }
}

/// Whether `entry` sits in a folder the layout holds (`inHeldFolder`): it then lists, and sorts, there.
pub(crate) fn in_held_folder(layout: &Layout, entry: Option<&ChatEntry>) -> bool {
    entry.and_then(|entry| entry.folder_id.as_ref()).is_some_and(|f| layout.folders.contains_key(f))
}

/// Chats in a removed folder go back to their project's unpinned list, where they were before
/// the folder: their own `order_key`, else their activity.
fn clear_folder(layout: &mut Layout, folder_id: &str) {
    let held: Vec<String> = layout
        .chats
        .iter()
        .filter(|(_, chat)| chat.folder_id.as_deref() == Some(folder_id))
        .map(|(id, _)| id.clone())
        .collect();
    for id in held {
        let mut entry = layout.chats[&id].clone();
        entry.folder_id = None;
        entry.folder_key = None;
        settle_chat(layout, &id, entry);
    }
}

/// Whether an id `op` carries is `__proto__` (`namesReservedId`): such an op changes nothing.
/// Names and colours are display text and may be anything.
fn names_reserved_id(op: &Op) -> bool {
    fn walk(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::String(s) => s == super::RESERVED_ID,
            serde_json::Value::Array(items) => items.iter().any(walk),
            serde_json::Value::Object(map) => {
                map.iter().any(|(field, inner)| field != "name" && field != "color" && walk(inner))
            }
            _ => false,
        }
    }
    serde_json::to_value(op).is_ok_and(|value| walk(&value))
}

/// The layout after `op`.
pub fn apply(layout: &mut Layout, op: &Op) {
    if names_reserved_id(op) {
        return;
    }
    match op {
        Op::AddGroup { id, name, color, before, after } => {
            if layout.groups.contains_key(id) {
                return;
            }
            let key = place(&sort_by_key(&layout.groups, |_| true), after.as_deref(), before.as_deref());
            layout.groups.insert(id.clone(), GroupEntry { name: name.clone(), color: color.clone(), key, collapsed: None });
        }
        Op::UpdateGroup { id, name, color } => {
            if let Some(group) = layout.groups.get_mut(id) {
                if let Some(name) = name {
                    group.name.clone_from(name);
                }
                if color.is_some() {
                    group.color.clone_from(color);
                }
            }
        }
        Op::RemoveGroup { id } => {
            if !layout.groups.contains_key(id) {
                return;
            }
            let mut last = ungrouped_siblings(layout, None).last().map(|(_, entry)| entry.key().to_string());
            let members: Vec<String> = sort_by_key(&layout.projects, |entry| entry.group_id.as_ref() == Some(id))
                .into_iter()
                .map(|(member, _)| member.to_string())
                .collect();
            layout.groups.remove(id);
            for member in members {
                let key = between(last.as_deref(), None);
                let entry = layout.projects.get_mut(&member).expect("a member");
                entry.group_id = None;
                entry.key = Some(key.clone());
                last = Some(key);
            }
        }
        Op::MoveGroup { id, before, after } => {
            if !layout.groups.contains_key(id) {
                return;
            }
            let siblings: Vec<_> =
                sort_by_key(&layout.groups, |_| true).into_iter().filter(|(other, _)| other != id).collect();
            let key = place(&siblings, after.as_deref(), before.as_deref());
            layout.groups.get_mut(id).expect("a group").key = key;
        }
        Op::MoveProject { id, group_id, before, after } => {
            let group_id = group_id.clone().filter(|g| layout.groups.contains_key(g));
            let key = {
                let siblings: Vec<_> = match &group_id {
                    None => ungrouped_siblings(layout, Some(id)),
                    Some(g) => sort_by_key(&layout.projects, |entry| entry.group_id.as_ref() == Some(g))
                        .into_iter()
                        .filter(|(other, _)| other != id)
                        .collect(),
                };
                place(&siblings, after.as_deref(), before.as_deref())
            };
            let collapsed = layout.projects.get(id).and_then(|entry| entry.collapsed);
            layout.projects.insert(id.clone(), ProjectEntry { group_id, key: Some(key), collapsed });
        }
        Op::ArrangeProjects { arrangement } => arrange_projects(layout, arrangement),
        Op::PlaceProjects { ids } => {
            for id in ids {
                if layout.projects.get(id).is_some_and(|entry| entry.key.is_some()) {
                    continue;
                }
                let key = place_last(&ungrouped_siblings(layout, None));
                // An entry with only a fold keeps it.
                let collapsed = layout.projects.get(id).and_then(|entry| entry.collapsed);
                layout.projects.insert(id.clone(), ProjectEntry { group_id: None, key: Some(key), collapsed });
            }
        }
        Op::ForgetProject { id } => {
            layout.projects.remove(id);
            let folders: Vec<String> =
                layout.folders.iter().filter(|(_, f)| f.project_id == *id).map(|(f, _)| f.clone()).collect();
            for folder in folders {
                layout.folders.remove(&folder);
                clear_folder(layout, &folder);
            }
        }
        Op::SetPinned { id, pinned, lower, upper } => {
            let mut entry = layout.chats.get(id).cloned().unwrap_or_default();
            if *pinned {
                entry.pin_key = Some(chat_key(lower.as_deref(), upper.as_deref()));
            } else if entry.pin_key.take().is_none() {
                return;
            }
            settle_chat(layout, id, entry);
        }
        Op::MoveChat { id, to, folder_id, lower, upper } => {
            // A folder that is gone by now (another device removed it before this write landed)
            // is no Recent destination: moving the chat out of where it is was never asked for.
            let gone = folder_id.as_ref().is_some_and(|f| !layout.folders.contains_key(f));
            if matches!(to, ChatBlock::Recent) && gone {
                return;
            }
            let mut entry = layout.chats.get(id).cloned().unwrap_or_default();
            let key = chat_key(lower.as_deref(), upper.as_deref());
            match to {
                ChatBlock::Pinned => entry.pin_key = Some(key),
                ChatBlock::Recent => {
                    entry.pin_key = None;
                    match folder_id.clone() {
                        // Into a folder: its place there is `folder_key`; `order_key` keeps its
                        // place outside.
                        Some(folder) => {
                            entry.folder_id = Some(folder);
                            entry.folder_key = Some(key);
                        }
                        None => {
                            entry.folder_id = None;
                            entry.folder_key = None;
                            entry.order_key = Some(key);
                        }
                    }
                }
            }
            settle_chat(layout, id, entry);
        }
        Op::ResetChatPosition { id } => {
            // The place the chat lists by: inside its folder, or among the unpinned.
            let Some(mut entry) = layout.chats.get(id).cloned() else { return };
            let field =
                if in_held_folder(layout, Some(&entry)) { &mut entry.folder_key } else { &mut entry.order_key };
            if field.take().is_some() {
                settle_chat(layout, id, entry);
            }
        }
        Op::FileChat { id, folder_id } => {
            let current = layout.chats.get(id);
            let mut entry = current.cloned().unwrap_or_default();
            match folder_id {
                None => {
                    if current.is_none_or(|c| c.folder_id.is_none()) {
                        return;
                    }
                    entry.folder_id = None;
                    entry.folder_key = None;
                }
                Some(folder) => {
                    if !layout.folders.contains_key(folder) {
                        return;
                    }
                    if current.is_some_and(|c| {
                        c.folder_id.as_deref() == Some(folder)
                            && c.folder_key.is_none()
                            && c.pin_key.is_none()
                    }) {
                        return;
                    }
                    entry.pin_key = None;
                    entry.folder_key = None;
                    entry.folder_id = Some(folder.clone());
                }
            }
            settle_chat(layout, id, entry);
        }
        Op::SetArchived { id, archived, at } => {
            let mut entry = layout.chats.get(id).cloned().unwrap_or_default();
            if *archived {
                entry.archived_at = Some(*at);
            } else if entry.archived_at.take().is_none() {
                return;
            }
            settle_chat(layout, id, entry);
        }
        Op::ForgetChat { id } => {
            layout.chats.remove(id);
        }
        Op::AddFolder { id, project_id, name, color, before, after } => {
            if layout.folders.contains_key(id) {
                return;
            }
            let siblings = sort_by_key(&layout.folders, |folder| folder.project_id == *project_id);
            let key = place(&siblings, after.as_deref(), before.as_deref());
            layout.folders.insert(
                id.clone(),
                FolderEntry { project_id: project_id.clone(), name: name.clone(), color: color.clone(), key, collapsed: None },
            );
        }
        Op::UpdateFolder { id, name, color } => {
            if let Some(folder) = layout.folders.get_mut(id) {
                if let Some(name) = name {
                    folder.name.clone_from(name);
                }
                if color.is_some() {
                    folder.color.clone_from(color);
                }
            }
        }
        Op::RemoveFolder { id } => {
            if layout.folders.remove(id).is_some() {
                clear_folder(layout, id);
            }
        }
        Op::MoveFolder { id, before, after } => {
            let Some(project) = layout.folders.get(id).map(|folder| folder.project_id.clone()) else { return };
            let siblings: Vec<_> = sort_by_key(&layout.folders, |folder| folder.project_id == project)
                .into_iter()
                .filter(|(other, _)| other != id)
                .collect();
            let key = place(&siblings, after.as_deref(), before.as_deref());
            layout.folders.get_mut(id).expect("a folder").key = key;
        }
        Op::SetCollapsed { target, id, collapsed } => match target {
            FoldTarget::Section => {
                layout.sections.entry(id.clone()).or_insert_with(SectionEntry::default).collapsed = Some(*collapsed);
            }
            FoldTarget::Group => {
                if let Some(entry) = layout.groups.get_mut(id) {
                    entry.collapsed = Some(*collapsed);
                }
            }
            FoldTarget::Project => {
                if let Some(entry) = layout.projects.get_mut(id) {
                    entry.collapsed = Some(*collapsed);
                }
            }
            FoldTarget::Folder => {
                if let Some(entry) = layout.folders.get_mut(id) {
                    entry.collapsed = Some(*collapsed);
                }
            }
        },
        Op::SetShowAll { section, show_all } => {
            layout.sections.entry(section.clone()).or_insert_with(SectionEntry::default).show_all = Some(*show_all);
        }
        Op::FoldProjects { ids, collapsed } => {
            for id in ids {
                if !layout.projects.contains_key(id) {
                    // A fold needs an entry to hold. An unplaced project's has no key: a place after
                    // the ungrouped projects would list it above unplaced ones that came before it.
                    if collapsed.is_none() {
                        continue;
                    }
                    layout.projects.insert(id.clone(), ProjectEntry { group_id: None, key: None, collapsed: None });
                }
                if let Some(entry) = layout.projects.get_mut(id) {
                    entry.collapsed = *collapsed;
                    if entry.collapsed.is_none() && entry.key.is_none() {
                        layout.projects.remove(id);
                    }
                }
            }
        }
        Op::SetFocusMode { on } => {
            layout.focus_mode = *on;
            if *on {
                for entry in layout.projects.values_mut() {
                    entry.collapsed = None;
                }
                // An entry that held only a fold holds nothing now.
                layout.projects.retain(|_, entry| entry.key.is_some());
            }
        }
        Op::SetView { project_sort, chat_sort, show } => {
            let changes = super::view_options::View { project_sort: *project_sort, chat_sort: *chat_sort, show: *show };
            layout.view = super::view_options::next_view(layout.view.as_ref(), &changes);
        }
    }
}

/// `arrangeProjects`: the groups replaced, every listed project placed in its list (a project
/// listed twice counts where it comes first); unlisted projects keep their entries.
fn arrange_projects(layout: &mut Layout, arrangement: &Arrangement) {
    let mut seen_groups = std::collections::HashSet::new();
    let listed: Vec<_> = arrangement.groups.iter().filter(|group| seen_groups.insert(group.id.as_str())).collect();
    layout.groups = listed
        .iter()
        .zip(spread_keys(listed.len()))
        .map(|(group, key)| {
            let entry = GroupEntry {
                name: group.name.clone(),
                color: group.color.clone(),
                key,
                collapsed: group.collapsed.then_some(true),
            };
            (group.id.clone(), entry)
        })
        .collect();
    let mut placed = std::collections::HashSet::new();
    let lists = listed
        .iter()
        .map(|group| (Some(group.id.clone()), &group.project_ids))
        .chain(std::iter::once((None, &arrangement.ungrouped)));
    for (group_id, ids) in lists {
        let members: Vec<&String> = ids.iter().filter(|id| placed.insert(id.as_str())).collect();
        let keys = spread_keys(members.len());
        for (id, key) in members.into_iter().zip(keys) {
            let collapsed = layout.projects.get(id).and_then(|entry| entry.collapsed);
            layout.projects.insert(id.clone(), ProjectEntry { group_id: group_id.clone(), key: Some(key), collapsed });
        }
    }
}
