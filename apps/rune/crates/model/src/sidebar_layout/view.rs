//! How the Rail lists the layout, and the whole-record changes (prune, the
//! import from `project-prefs`). Port of `src/renderer/lib/sidebar-layout/view.ts`.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use super::ops::{ChatBlock, Op};
use super::order_key::{implied_key, spread_keys};
use super::{FolderEntry, GroupEntry, Layout, ProjectEntry, RESERVED_ID, cmp_ids, sort_by_key};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRows {
    pub id: String,
    pub group: GroupEntry,
    pub project_ids: Vec<String>,
}

/// `SidebarProjectLayout`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectLayout {
    pub groups: Vec<GroupRows>,
    /// Placed ungrouped projects by key, then unplaced ones in input order.
    pub ungrouped: Vec<String>,
}

/// `layoutSidebarProjects`: how the Rail lists `project_ids` (the open projects).
#[must_use]
pub fn layout_projects(layout: &Layout, project_ids: &[String]) -> ProjectLayout {
    let listed: HashSet<&str> = project_ids.iter().map(String::as_str).collect();
    let placed: Vec<(&str, &ProjectEntry)> =
        sort_by_key(&layout.projects, |_| true).into_iter().filter(|(id, _)| listed.contains(id)).collect();
    let groups = sort_by_key(&layout.groups, |_| true)
        .into_iter()
        .map(|(id, group)| GroupRows {
            id: id.to_string(),
            group: group.clone(),
            project_ids: placed
                .iter()
                .filter(|(_, entry)| entry.group_id.as_deref() == Some(id))
                .map(|(project, _)| (*project).to_string())
                .collect(),
        })
        .collect();
    let mut ungrouped: Vec<String> = placed
        .iter()
        .filter(|(_, entry)| entry.group_id.as_ref().is_none_or(|g| !layout.groups.contains_key(g)))
        .map(|(id, _)| (*id).to_string())
        .collect();
    ungrouped.extend(project_ids.iter().filter(|id| layout.projects.get(*id).is_none_or(|e| e.key.is_none())).cloned());
    ProjectLayout { groups, ungrouped }
}

/// `isProjectExpanded`: a fold the user set wins; otherwise focus mode shows
/// only the open project's chats, and without it every project's.
#[must_use]
pub fn is_project_expanded(layout: &Layout, project_id: &str, active_project_id: Option<&str>) -> bool {
    match layout.projects.get(project_id).and_then(|entry| entry.collapsed) {
        Some(collapsed) => !collapsed,
        None => !layout.focus_mode || Some(project_id) == active_project_id,
    }
}

/// `SidebarChat`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    /// Epoch ms of the last activity.
    pub last_activity_at: f64,
}

/// `chatSortKey`: the key a chat sorts by among its project's unpinned chats in no folder (its
/// `order_key`, else its activity), a chat listed there with another project's folder too.
#[must_use]
pub fn chat_sort_key(layout: &Layout, chat: &Chat) -> String {
    layout.chats.get(&chat.id).and_then(|entry| entry.order_key.clone()).unwrap_or_else(|| implied_key(chat.last_activity_at))
}

/// `folderSortKey`: the key a chat sorts by inside its folder (`folder_key`, else its activity).
fn folder_sort_key(layout: &Layout, chat: &Chat) -> String {
    layout.chats.get(&chat.id).and_then(|entry| entry.folder_key.clone()).unwrap_or_else(|| implied_key(chat.last_activity_at))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropBounds {
    pub lower: Option<String>,
    pub upper: Option<String>,
}

/// `chatDropBounds`: the bounds of a chat dropped at `index` among `rows` (the
/// unpinned chats of one list as shown, the dragged chat left out). At the top
/// it lands just above the newest activity in the list.
#[must_use]
pub fn chat_drop_bounds(layout: &Layout, rows: &[Chat], index: i64) -> DropBounds {
    drop_bounds_by(layout, rows, index, chat_sort_key)
}

/// `chatDropBounds` with the key the rows sort by (the unpinned's, or a folder's).
fn drop_bounds_by(
    layout: &Layout,
    rows: &[Chat],
    index: i64,
    key_of: fn(&Layout, &Chat) -> String,
) -> DropBounds {
    let at = usize::try_from(index.max(0)).unwrap_or(0).min(rows.len());
    let upper = rows.get(at).map(|row| key_of(layout, row));
    if at > 0 {
        return DropBounds { lower: Some(key_of(layout, &rows[at - 1])), upper };
    }
    let Some(newest) = rows.iter().map(|row| row.last_activity_at).reduce(f64::max) else {
        return DropBounds { lower: None, upper: None };
    };
    let lower = implied_key(newest + 1.0);
    let lower = upper.as_ref().is_none_or(|upper| lower < *upper).then_some(lower);
    DropBounds { lower, upper }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRows {
    pub id: String,
    pub folder: FolderEntry,
    pub chat_ids: Vec<String>,
}

/// `SidebarChatLayout`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatLayout {
    pub pinned: Vec<String>,
    pub folders: Vec<FolderRows>,
    pub recent: Vec<String>,
    /// Newest archive first.
    pub archived: Vec<String>,
}

fn by_key_then_id(rows: &mut [(String, String)]) -> Vec<String> {
    rows.sort_by(|(a_id, a), (b_id, b)| a.cmp(b).then_with(|| cmp_ids(a_id, b_id)));
    rows.iter().map(|(id, _)| id.clone()).collect()
}

/// `layoutSidebarChats`: one project's Pinned block, folders, unpinned chats and
/// Archived shelf. A chat in a folder of another project, or of no folder the
/// layout holds, lists with the unpinned.
#[must_use]
pub fn layout_chats(layout: &Layout, project_id: &str, chats: &[Chat]) -> ChatLayout {
    let folders = sort_by_key(&layout.folders, |folder| folder.project_id == project_id);
    let mut in_folder: BTreeMap<&str, Vec<(String, String)>> =
        folders.iter().map(|(id, _)| (*id, Vec::new())).collect();
    let (mut pinned, mut recent, mut archived) = (Vec::new(), Vec::new(), Vec::new());
    for chat in chats {
        let entry = layout.chats.get(&chat.id);
        if let Some(at) = entry.and_then(|entry| entry.archived_at) {
            archived.push((chat.id.clone(), at));
            continue;
        }
        if let Some(pin) = entry.and_then(|entry| entry.pin_key.clone()) {
            pinned.push((chat.id.clone(), pin));
            continue;
        }
        // The list the chat shows in picks its key: a folder of this project, or the unpinned.
        match entry.and_then(|entry| entry.folder_id.as_deref()).and_then(|f| in_folder.get_mut(f)) {
            Some(folder) => folder.push((chat.id.clone(), folder_sort_key(layout, chat))),
            None => recent.push((chat.id.clone(), chat_sort_key(layout, chat))),
        }
    }
    archived.sort_by(|(a_id, a), (b_id, b)| b.total_cmp(a).then_with(|| cmp_ids(a_id, b_id)));
    ChatLayout {
        pinned: by_key_then_id(&mut pinned),
        folders: folders
            .iter()
            .map(|(id, folder)| FolderRows {
                id: (*id).to_string(),
                folder: (*folder).clone(),
                chat_ids: by_key_then_id(in_folder.get_mut(id).expect("a folder")),
            })
            .collect(),
        recent: by_key_then_id(&mut recent),
        archived: archived.into_iter().map(|(id, _)| id).collect(),
    }
}

/// What the host still has, for [`prune`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub project_ids: Vec<String>,
    pub chat_ids: Vec<String>,
}

/// `pruneSidebarLayout`: without entries for gone projects and chats; folders
/// of a gone project go too, and their chats leave them.
pub fn prune(layout: &mut Layout, live: &Live) {
    let projects: HashSet<&str> = live.project_ids.iter().map(String::as_str).collect();
    let chats: HashSet<&str> = live.chat_ids.iter().map(String::as_str).collect();
    layout.projects.retain(|id, _| projects.contains(id.as_str()));
    layout.folders.retain(|_, folder| projects.contains(folder.project_id.as_str()));
    let folders = &layout.folders;
    layout.chats.retain(|id, chat| {
        if !chats.contains(id.as_str()) {
            return false;
        }
        if chat.folder_id.as_ref().is_some_and(|f| !folders.contains_key(f)) {
            chat.folder_id = None;
            chat.folder_key = None;
        }
        !chat.is_empty()
    });
}

/// A `project-prefs` group (`PersistedProjectGroup`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrefsGroup {
    pub id: String,
    pub name: String,
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub is_collapsed: Option<bool>,
    #[serde(default)]
    pub color: Option<String>,
}

/// `sidebarLayoutFromProjectPrefs`: the first shared layout, from a device's
/// groups and order.
#[must_use]
pub fn from_project_prefs(groups: &[PrefsGroup], order: &[String]) -> Layout {
    let mut layout = Layout::default();
    let mut group_of: BTreeMap<&str, &str> = BTreeMap::new();
    // No table holds `__proto__` (`parse`), as in TypeScript.
    let kept: Vec<&PrefsGroup> = groups.iter().filter(|group| group.id != RESERVED_ID).collect();
    for (group, key) in kept.iter().zip(spread_keys(kept.len())) {
        layout.groups.insert(
            group.id.clone(),
            GroupEntry {
                name: group.name.clone(),
                color: group.color.clone(),
                key,
                collapsed: (group.is_collapsed == Some(true)).then_some(true),
            },
        );
        for project in &group.project_ids {
            group_of.entry(project).or_insert(&group.id);
        }
    }
    let mut seen = HashSet::new();
    let ordered: Vec<&String> = order
        .iter()
        .chain(groups.iter().flat_map(|group| &group.project_ids))
        .filter(|id| id.as_str() != RESERVED_ID && seen.insert(id.as_str()))
        .collect();
    for (id, key) in ordered.iter().zip(spread_keys(ordered.len())) {
        let group_id = group_of.get(id.as_str()).map(|g| (*g).to_string());
        layout.projects.insert((*id).clone(), ProjectEntry { group_id, key: Some(key), collapsed: None });
    }
    layout
}

/// `SidebarArrangedGroup`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrangedGroup {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub collapsed: bool,
    pub project_ids: Vec<String>,
}

/// `SidebarArrangement`: the project list as the store holds it. Two arrangements are the
/// same when they are equal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Arrangement {
    pub groups: Vec<ArrangedGroup>,
    pub ungrouped: Vec<String>,
}

/// `projectArrangement`: what the layout gives `project_ids` (the store's projects).
#[must_use]
pub fn project_arrangement(layout: &Layout, project_ids: &[String]) -> Arrangement {
    let ProjectLayout { groups, ungrouped } = layout_projects(layout, project_ids);
    Arrangement {
        groups: groups
            .into_iter()
            .map(|rows| ArrangedGroup {
                id: rows.id,
                name: rows.group.name,
                color: rows.group.color,
                collapsed: rows.group.collapsed == Some(true),
                project_ids: rows.project_ids,
            })
            .collect(),
        ungrouped,
    }
}

/// A store group, as `arrangementFromGroups` reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub is_collapsed: Option<bool>,
    pub project_ids: Vec<String>,
}

/// `arrangementFromGroups`: the store's groups in order with the listed projects each holds (a
/// project in two groups counts for the first), then the projects of `order` in no group.
#[must_use]
pub fn arrangement_from_groups(groups: &[StoreGroup], order: &[String]) -> Arrangement {
    let listed: HashSet<&str> = order.iter().map(String::as_str).collect();
    let mut grouped: HashSet<&str> = HashSet::new();
    let mut seen_groups: HashSet<&str> = HashSet::new();
    let mut arranged = Vec::new();
    for group in groups {
        if !seen_groups.insert(group.id.as_str()) {
            continue;
        }
        let project_ids = group
            .project_ids
            .iter()
            .filter(|id| listed.contains(id.as_str()) && grouped.insert(id.as_str()))
            .cloned()
            .collect();
        arranged.push(ArrangedGroup {
            id: group.id.clone(),
            name: group.name.clone(),
            color: group.color.clone(),
            collapsed: group.is_collapsed == Some(true),
            project_ids,
        });
    }
    let ungrouped = order.iter().filter(|id| !grouped.contains(id.as_str())).cloned().collect();
    Arrangement { groups: arranged, ungrouped }
}

/// `orderedChatIds`: one project's chats as the Rail lists them (Pinned, folders, the rest).
#[must_use]
pub fn ordered_chat_ids(layout: &Layout, project_id: &str, chats: &[Chat]) -> Vec<String> {
    let ChatLayout { pinned, folders, recent, .. } = layout_chats(layout, project_id, chats);
    pinned.into_iter().chain(folders.into_iter().flat_map(|f| f.chat_ids)).chain(recent).collect()
}

/// `planChatPin`: pin a chat at the end of its project's Pinned block, or unpin it; `None`
/// when it already is.
#[must_use]
pub fn plan_chat_pin(layout: &Layout, project_id: &str, chats: &[Chat], id: &str, pinned: bool) -> Option<Op> {
    let is_pinned = layout.chats.get(id).is_some_and(|c| c.pin_key.is_some());
    if is_pinned == pinned {
        return None;
    }
    if !pinned {
        return Some(Op::SetPinned { id: id.to_owned(), pinned: false, lower: None, upper: None });
    }
    let block = layout_chats(layout, project_id, chats).pinned;
    let lower = block.last().and_then(|last| layout.chats.get(last)).and_then(|c| c.pin_key.clone());
    Some(Op::SetPinned { id: id.to_owned(), pinned: true, lower, upper: None })
}

/// `planChatPlace`: the ops that place a chat at `index` of a block of its project (Pinned, the
/// chats in no folder, or with `folder_id` the chats of that folder of the project), counted
/// with the chat itself left out. Usually one `MoveChat`; when the slot's neighbours share a
/// key, the rows of that tie from the slot down get keys of their own first, in their order.
/// `None` for a chat the project does not list, or a folder that is not one of the project's.
#[must_use]
pub fn plan_chat_place(
    layout: &Layout,
    project_id: &str,
    chats: &[Chat],
    id: &str,
    to: ChatBlock,
    index: i64,
    folder_id: Option<&str>,
) -> Option<Vec<Op>> {
    let ChatLayout { pinned, folders, recent, .. } = layout_chats(layout, project_id, chats);
    let listed = pinned.iter().chain(&recent).chain(folders.iter().flat_map(|f| &f.chat_ids)).any(|c| c == id);
    if !listed {
        return None;
    }
    let into = folder_id.filter(|_| to == ChatBlock::Recent);
    let folder = match into {
        Some(into) => Some(folders.into_iter().find(|f| f.id == into)?),
        None => None,
    };
    let into = into.map(str::to_owned);
    let in_folder = folder.is_some();
    let block = match (to, folder) {
        (ChatBlock::Pinned, _) => pinned,
        (ChatBlock::Recent, Some(folder)) => folder.chat_ids,
        (ChatBlock::Recent, None) => recent,
    };
    let block: Vec<String> = block.into_iter().filter(|c| c != id).collect();
    let at = usize::try_from(index.max(0)).unwrap_or(0).min(block.len());
    let sort_key: fn(&Layout, &Chat) -> String = if in_folder {
        folder_sort_key
    } else {
        chat_sort_key
    };
    let key_of = |other: &str| -> Option<String> {
        if to == ChatBlock::Pinned {
            return layout.chats.get(other).and_then(|c| c.pin_key.clone());
        }
        chats.iter().find(|c| c.id == other).map(|chat| sort_key(layout, chat))
    };
    let (lower, mut upper) = if to == ChatBlock::Recent {
        let rows: Vec<Chat> = block.iter().filter_map(|other| chats.iter().find(|c| c.id == *other).cloned()).collect();
        let DropBounds { lower, upper } = drop_bounds_by(layout, &rows, i64::try_from(at).unwrap_or(i64::MAX), sort_key);
        (lower, upper)
    } else {
        (at.checked_sub(1).and_then(|i| key_of(&block[i])), block.get(at).and_then(|other| key_of(other)))
    };
    let mut ops = Vec::new();
    if let (Some(low), Some(high)) = (&lower, &upper)
        && low >= high
    {
        // A tie: the rows from the slot down that sort at or above `lower` move just under it,
        // in their order, before the chat lands above them.
        let mut end = at;
        while end < block.len() && key_of(&block[end]).unwrap_or_default() <= *low {
            end += 1;
        }
        let next = block.get(end).and_then(|other| key_of(other));
        let mut previous = low.clone();
        for (row, other) in block.iter().enumerate().take(end).skip(at) {
            // With no row after the tie, the keys stay just above it (`previous` + one digit), so
            // a chat with older activity, listed later, still sorts under the tie.
            let bound = next.clone().unwrap_or_else(|| format!("{previous}W"));
            ops.push(Op::MoveChat {
                id: other.clone(),
                to,
                folder_id: into.clone(),
                lower: Some(previous.clone()),
                upper: Some(bound.clone()),
            });
            previous = super::order_key::between(Some(&previous), Some(&bound));
            if row == at {
                upper = Some(previous.clone());
            }
        }
    }
    ops.push(Op::MoveChat { id: id.to_owned(), to, folder_id: into, lower, upper });
    Some(ops)
}

/// `chatMoveBlocks`: the blocks a chat moves one row at a time within, Pinned, each folder and
/// the chats in no folder. A row can move up unless it is first in its block, and down unless it
/// is last, so a list can tell that from these without a plan.
#[must_use]
pub fn chat_move_blocks(arrangement: &ChatLayout) -> Vec<&[String]> {
    let mut blocks: Vec<&[String]> = vec![&arrangement.pinned];
    blocks.extend(arrangement.folders.iter().map(|f| f.chat_ids.as_slice()));
    blocks.push(&arrangement.recent);
    blocks
}

/// `planChatMove`: the ops that move a chat one row up (`-1`) or down (`1`) inside its block
/// (Pinned, its folder, or the chats in no folder); `None` at the block's edge or for a chat
/// the project does not list.
#[must_use]
pub fn plan_chat_move(layout: &Layout, project_id: &str, chats: &[Chat], id: &str, step: i64) -> Option<Vec<Op>> {
    let arrangement = layout_chats(layout, project_id, chats);
    let block = chat_move_blocks(&arrangement).into_iter().find(|rows| rows.iter().any(|c| c == id))?;
    let in_pinned = arrangement.pinned.iter().any(|c| c == id);
    let folder_id =
        if in_pinned { None } else { arrangement.folders.iter().find(|f| f.chat_ids.iter().any(|c| c == id)).map(|f| f.id.clone()) };
    let at = block.iter().position(|c| c == id)?;
    let target = i64::try_from(at).ok()? + step;
    if target < 0 || target >= i64::try_from(block.len()).ok()? {
        return None;
    }
    let to = if in_pinned { ChatBlock::Pinned } else { ChatBlock::Recent };
    plan_chat_place(layout, project_id, chats, id, to, target, folder_id.as_deref())
}
