//! Pins and manual order of a project's chats (issue #2957), as `rail-chat-arrange.ts` does:
//! on the shared sidebar layout, the Pinned block first, then the rest by their manual place
//! or activity. Before the record is read, chats keep activity order and offer no pin or move.

use model::acp::launch_failed::is_launch_placeholder;
use std::borrow::Cow;

use model::chats::Chat;
use model::sidebar_layout::ops::ChatBlock;
use model::sidebar_layout::{self, Layout, Op, view_options};

use crate::State;

/// What a chat row's menu and keys can do to its place (`ChatArrange`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Arrange {
    pub pinned: bool,
    /// In the Archived shelf, out of the lists (Unarchive brings it back where it was).
    pub archived: bool,
    /// A manual place in its list, its folder or the unpinned (Reset position applies).
    pub placed: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    /// The chat sort is Created or Name, so an unpinned row has no manual order: Move up, Move
    /// down, Reset position and drops between rows are off (`sortLocked`).
    pub sort_locked: bool,
    /// The folder holding the chat.
    pub folder_id: Option<String>,
    /// The project's folders in order, `(id, name)`: "Move to folder" offers them.
    pub folders: Vec<(String, String)>,
}

/// One row of a project's chat list (`RailChatListRow`): a chat, or a folder row above its
/// chats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ListRow<'a> {
    Chat(&'a Chat),
    Folder {
        id: &'a str,
        name: &'a str,
        count: usize,
        collapsed: bool,
    },
}

/// The name a new folder gets until it is renamed (`NEW_FOLDER_NAME`).
pub(crate) const NEW_FOLDER_NAME: &str = "New folder";

/// `railChatListRows`: the Pinned block, each folder's row with its chats under it (none while
/// folded), then the rest. With no layout, or `flat` (the collapsed rail), `chats` in order.
/// `kept_folders` (the rail filter keeps only some chats; `None` while it is off): a folder shows
/// only when it holds one of them or is listed there (its own name matched, or it is being
/// named), and unfolded.
/// `keep` stays under its folder's row while the folder is folded: the chat being renamed,
/// whose field must show (F2 on the collapsed rail's flat icons can start it on any chat).
pub(crate) fn list_rows<'a>(
    chats: &[&'a Chat],
    layout: Option<&'a Layout>,
    project_id: &str,
    flat: bool,
    kept_folders: Option<&[String]>,
    keep: Option<&str>,
) -> Vec<ListRow<'a>> {
    let filtered = kept_folders.is_some();
    let Some(layout) = layout.filter(|_| !flat) else {
        return chats.iter().map(|c| ListRow::Chat(c)).collect();
    };
    let rows: Vec<sidebar_layout::Chat> = chats
        .iter()
        .map(|c| sidebar_layout::Chat { id: layout_chat_id(layout, c).to_owned(), last_activity_at: c.last_activity_at })
        .collect();
    // `keep` names a row; the layout lists chats by the id their entries are kept under.
    let keep = keep.map(|keep| chats.iter().find(|c| c.session_id == keep).map_or(keep, |c| layout_chat_id(layout, c)));
    let sidebar_layout::ChatLayout {
        pinned,
        folders,
        recent,
        ..
    } = sorted_layout(layout, project_id, &rows, chats.iter().copied());
    let take = |ids: &[String]| -> Vec<ListRow<'a>> {
        ids.iter()
            .filter_map(|id| chats.iter().find(|c| layout_chat_id(layout, c) == id))
            .map(|c| ListRow::Chat(c))
            .collect()
    };
    let mut out = take(&pinned);
    for folder in &folders {
        // The row borrows the layout's own folder entry, which outlives this list.
        let Some((id, entry)) = layout.folders.get_key_value(&folder.id) else {
            continue;
        };
        if filtered && folder.chat_ids.is_empty() && !kept_folders.is_some_and(|kept| kept.contains(&folder.id)) {
            continue;
        }
        let collapsed = !filtered && entry.collapsed == Some(true);
        out.push(ListRow::Folder {
            id,
            name: &entry.name,
            count: folder.chat_ids.len(),
            collapsed,
        });
        if collapsed {
            let kept: Vec<String> = folder.chat_ids.iter().filter(|id| keep == Some(id.as_str())).cloned().collect();
            out.extend(take(&kept));
        } else {
            out.extend(take(&folder.chat_ids));
        }
    }
    out.extend(take(&recent));
    out
}

/// `layoutChatId`: the id a chat's shared layout entry is under. An agent switch folds the old
/// session into a row keyed by the new one (`absorbed`, oldest first), while the entry stays
/// under the id it was written for: the newest member that has an entry carries the chat's
/// place, and a chat with none uses its row id.
pub(crate) fn layout_chat_id<'c>(layout: &Layout, chat: &'c Chat) -> &'c str {
    chat.absorbed
        .iter()
        .chain([&chat.session_id])
        .rev()
        .find(|id| layout.chats.contains_key(*id))
        .unwrap_or(&chat.session_id)
}

/// `sortedChatLayout`: the project's chat layout in the chat sort's order. Recent activity is the
/// layout's own (manual places over activity); Created and Name sort the unpinned lists, and
/// Pinned stays on top as it is.
fn sorted_layout<'c>(
    layout: &Layout,
    project_id: &str,
    rows: &[sidebar_layout::Chat],
    chats: impl Iterator<Item = &'c Chat>,
) -> sidebar_layout::ChatLayout {
    let arranged = sidebar_layout::layout_chats(layout, project_id, rows);
    let sort = view_options::rail_view(Some(layout)).chat_sort;
    if sort == view_options::ChatSort::Activity {
        return arranged;
    }
    let sortables: Vec<view_options::SortableChat> = chats
        .map(|c| view_options::SortableChat { id: layout_chat_id(layout, c).to_owned(), title: c.label().to_owned(), created_at: c.created_at })
        .collect();
    view_options::sort_chat_layout(arranged, sort, &sortables)
}

fn layout_chats(layout: &Layout, chats: &[Cow<'_, Chat>]) -> Vec<sidebar_layout::Chat> {
    chats
        .iter()
        .map(|c| sidebar_layout::Chat { id: layout_chat_id(layout, c).to_owned(), last_activity_at: c.last_activity_at })
        .collect()
}

/// `archivedChatCards`: the archived of `chats`, newest archive first (none without a layout).
pub(crate) fn archived_chats<'a>(chats: Vec<Cow<'a, Chat>>, layout: Option<&Layout>, project_id: &str) -> Vec<Cow<'a, Chat>> {
    let Some(layout) = layout else { return Vec::new() };
    let order = sidebar_layout::layout_chats(layout, project_id, &layout_chats(layout, &chats)).archived;
    let mut rest: Vec<Option<Cow<'a, Chat>>> = chats.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|id| rest.iter_mut().find(|c| c.as_ref().is_some_and(|c| layout_chat_id(layout, c) == id)).and_then(Option::take))
        .collect()
}

/// `orderChatCards`: `chats` in the order the layout gives them (as they are without one).
pub(crate) fn order_chats<'a>(chats: Vec<Cow<'a, Chat>>, layout: Option<&Layout>, project_id: &str) -> Vec<Cow<'a, Chat>> {
    let Some(layout) = layout else { return chats };
    let sidebar_layout::ChatLayout { pinned, folders, recent, .. } =
        sorted_layout(layout, project_id, &layout_chats(layout, &chats), chats.iter().map(|c| &**c));
    let order: Vec<String> = pinned.into_iter().chain(folders.into_iter().flat_map(|f| f.chat_ids)).chain(recent).collect();
    let mut rest: Vec<Option<Cow<'a, Chat>>> = chats.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|id| {
            rest.iter_mut().find(|c| c.as_ref().is_some_and(|c| layout_chat_id(layout, c) == id)).and_then(Option::take)
        })
        .collect()
}

/// Under the Created or Name chat sort an unpinned chat has no manual order; Pinned keeps its own.
fn sort_locked(layout: &Layout, entry: Option<&sidebar_layout::ChatEntry>) -> bool {
    view_options::rail_view(Some(layout)).chat_sort != view_options::ChatSort::Activity && entry.is_none_or(|e| e.pin_key.is_none())
}

/// Which half of a chat row a dragged chat is over (`ChatDropEdge`): it lands above or below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DropEdge {
    Before,
    After,
}

/// The half of `rect` (`[x, y, w, h]`) that `y` is in (`chatDropEdge`).
pub(crate) fn drop_edge(y: f32, rect: [f32; 4]) -> DropEdge {
    if y < rect[1] + rect[3] / 2.0 { DropEdge::Before } else { DropEdge::After }
}

/// `planChatDrop`: the ops that drop `dragged` above or below `target` in the target's block (a
/// pinned row pins it there, a row in a folder files it there). `None` when the drop changes
/// nothing or either chat is not one of the project's.
pub(crate) fn plan_chat_drop(
    layout: &Layout,
    project_id: &str,
    chats: &[sidebar_layout::Chat],
    dragged: &str,
    target: &str,
    edge: DropEdge,
) -> Option<Vec<Op>> {
    if dragged == target {
        return None;
    }
    let sidebar_layout::ChatLayout { pinned, folders, recent, .. } = sidebar_layout::layout_chats(layout, project_id, chats);
    let folder = folders.into_iter().find(|f| f.chat_ids.iter().any(|c| c == target));
    let folder_id = folder.as_ref().map(|f| f.id.clone());
    let (to, block) = if pinned.iter().any(|c| c == target) {
        (ChatBlock::Pinned, pinned)
    } else if let Some(folder) = folder {
        (ChatBlock::Recent, folder.chat_ids)
    } else if recent.iter().any(|c| c == target) {
        (ChatBlock::Recent, recent)
    } else {
        return None;
    };
    let rest: Vec<&String> = block.iter().filter(|c| *c != dragged).collect();
    let index = rest.iter().position(|c| *c == target)? + usize::from(edge == DropEdge::After);
    // Dropped back where it is: nothing to write.
    if block.iter().position(|c| c == dragged) == Some(index) {
        return None;
    }
    sidebar_layout::plan_chat_place(layout, project_id, chats, dragged, to, i64::try_from(index).ok()?, folder_id.as_deref())
}

/// Alt+Up / Alt+Down on a chat row (`chatMoveKey`).
pub(crate) fn move_key(key: &rune::KeyEvent) -> Option<i64> {
    let alt_only = rune::Mods { alt: true, ..rune::Mods::default() };
    if key.mods != alt_only {
        return None;
    }
    match key.key {
        rune::Key::Up => Some(-1),
        rune::Key::Down => Some(1),
        _ => None,
    }
}

impl State {
    /// The project's chats as the rail lists them, for the arrange plans, and the id `chat_id`'s
    /// layout entry is under, so ops on a switched chat land where its place is kept.
    fn arrange_chats(&self, project_id: &str, chat_id: &str) -> Option<(Layout, Vec<sidebar_layout::Chat>, String)> {
        let layout = self.session.sidebar.shown()?.clone();
        let project = self.session.projects.store.projects.iter().find(|p| p.id == project_id)?;
        let ix = crate::rail_live::RailIndex::new(self);
        // The shared layout keeps no place for a chat only this client has.
        if is_launch_placeholder(chat_id) {
            return None;
        }
        let mut rows = ix.project_chats(project);
        rows.retain(|c| !is_launch_placeholder(&c.session_id));
        // An archived row resolves its entry too (as React's arrange takes archived cards), so a
        // chat archived before an agent switch still reads as archived under its new session.
        let archived = ix.project_archived(project);
        let row = rows.iter().chain(&archived).find(|c| c.session_id == chat_id);
        let id = row.map_or(chat_id, |c| layout_chat_id(&layout, c)).to_owned();
        let chats = layout_chats(&layout, &rows);
        Some((layout, chats, id))
    }

    /// The arrange actions of a project chat, `None` without a shared layout.
    pub(crate) fn chat_arrange(&self, project_id: &str, chat_id: &str) -> Option<Arrange> {
        let (layout, chats, id) = self.arrange_chats(project_id, chat_id)?;
        let entry = layout.chats.get(&id);
        // Whether the row can move comes from its place in its block; the plan is built when
        // it moves.
        let arrangement = sidebar_layout::layout_chats(&layout, project_id, &chats);
        let place = sidebar_layout::chat_move_blocks(&arrangement)
            .into_iter()
            .find_map(|rows| Some((rows.iter().position(|c| *c == id)?, rows.len())));
        let in_folder = entry.and_then(|e| e.folder_id.as_ref()).is_some_and(|f| layout.folders.contains_key(f));
        let folders = arrangement.folders;
        let sort_locked = sort_locked(&layout, entry);
        Some(Arrange {
            sort_locked,
            pinned: entry.is_some_and(|e| e.pin_key.is_some()),
            archived: entry.is_some_and(|e| e.archived_at.is_some()),
            placed: entry.is_some_and(|e| if in_folder { e.folder_key.is_some() } else { e.order_key.is_some() }),
            can_move_up: !sort_locked && place.is_some_and(|(at, _)| at > 0),
            can_move_down: !sort_locked && place.is_some_and(|(at, len)| at + 1 < len),
            folder_id: folders.iter().find(|f| f.chat_ids.iter().any(|c| *c == id)).map(|f| f.id.clone()),
            folders: folders.into_iter().map(|f| (f.id, f.folder.name)).collect(),
        })
    }

    pub(crate) fn pin_chat(&mut self, project_id: &str, chat_id: &str, pinned: bool) {
        let Some((layout, chats, id)) = self.arrange_chats(project_id, chat_id) else { return };
        if let Some(op) = sidebar_layout::plan_chat_pin(&layout, project_id, &chats, &id, pinned) {
            log::info!("[rail] {} chat", if pinned { "pin" } else { "unpin" });
            self.sidebar_apply(op);
        }
    }

    pub(crate) fn move_chat(&mut self, project_id: &str, chat_id: &str, step: i64) {
        let Some((layout, chats, id)) = self.arrange_chats(project_id, chat_id) else { return };
        if sort_locked(&layout, layout.chats.get(&id)) {
            log::info!("[rail] move chat ignored: chats sort by {:?}", view_options::rail_view(Some(&layout)).chat_sort);
            return;
        }
        if let Some(ops) = sidebar_layout::plan_chat_move(&layout, project_id, &chats, &id, step) {
            log::info!("[rail] move chat {}", if step < 0 { "up" } else { "down" });
            for op in ops {
                self.sidebar_apply(op);
            }
        }
    }

    /// Whether `dragged` can drop on `target`'s row: another chat of the project (`takes`).
    pub(crate) fn chat_takes_drop(&self, project_id: &str, target: &str, dragged: &str) -> bool {
        // Both rows go by the id their entries are kept under, as the drop's ops do.
        let Some((layout, chats, target)) = self.arrange_chats(project_id, target) else { return false };
        let Some((_, _, dragged)) = self.arrange_chats(project_id, dragged) else { return false };
        !sort_locked(&layout, layout.chats.get(&target))
            && layout.chats.get(&target).is_none_or(|e| e.archived_at.is_none())
            && dragged != target
            && chats.iter().any(|c| c.id == dragged)
    }

    /// Archive (`true`) or unarchive (`false`) a chat (`archive`).
    pub(crate) fn archive_chat(&mut self, chat_id: &str, archived: bool) {
        log::info!("[rail] {} chat", if archived { "archive" } else { "unarchive" });
        let at = crate::editor_host::epoch_ms();
        let id = self.chat_layout_id(chat_id);
        self.sidebar_apply(Op::SetArchived { id, archived, at });
    }

    /// Whether the shared layout has `chat_id` archived. The Archived shelf draws no rename
    /// field, so an archived row offers no Rename (menu item or F2), as React's.
    pub(crate) fn chat_archived(&self, chat_id: &str) -> bool {
        let id = self.chat_layout_id(chat_id);
        self.session.sidebar.shown().and_then(|l| l.chats.get(&id)).is_some_and(|e| e.archived_at.is_some())
    }

    /// The id `chat_id`'s layout entry is kept under (`layout_chat_id`): a chat an agent switch
    /// continued in a new session keeps the entry of the session it came from.
    fn chat_layout_id(&self, chat_id: &str) -> String {
        let project = self.session.chats.list().iter().find(|c| c.session_id == chat_id).and_then(|c| c.project_id.clone());
        project.and_then(|p| self.arrange_chats(&p, chat_id)).map_or_else(|| chat_id.to_owned(), |(_, _, id)| id)
    }

    /// Whether a project's Archived shelf is open (`useArchivedShelfOpen`): shut unless opened.
    pub(crate) fn archived_shelf_open(&self, project_id: &str) -> bool {
        self.session.sidebar.shown().and_then(|l| l.sections.get(&format!("archived:{project_id}"))).and_then(|s| s.collapsed)
            == Some(false)
    }

    pub(crate) fn toggle_archived_shelf(&mut self, project_id: &str) {
        let open = self.archived_shelf_open(project_id);
        log::info!("[rail] {} archived chats {project_id}", if open { "close" } else { "open" });
        self.sidebar_apply(Op::SetCollapsed {
            target: sidebar_layout::ops::FoldTarget::Section,
            id: format!("archived:{project_id}"),
            collapsed: open,
        });
    }

    /// Drop `dragged` above or below `target`; `false` when nothing changed (`drop`).
    pub(crate) fn drop_chat(&mut self, project_id: &str, dragged: &str, target: &str, edge: DropEdge) -> bool {
        let Some((layout, chats, target)) = self.arrange_chats(project_id, target) else { return false };
        let Some((_, _, dragged)) = self.arrange_chats(project_id, dragged) else { return false };
        if sort_locked(&layout, layout.chats.get(&target)) {
            return false;
        }
        let Some(ops) = plan_chat_drop(&layout, project_id, &chats, &dragged, &target, edge) else { return false };
        log::info!("[rail] drop chat {}", if edge == DropEdge::Before { "before" } else { "after" });
        for op in ops {
            self.sidebar_apply(op);
        }
        true
    }

    /// File a chat into a folder, or take it out of its folder (`None`) (`file`).
    pub(crate) fn file_chat(&mut self, chat_id: &str, folder_id: Option<&str>) {
        match folder_id {
            Some(_) => log::info!("[rail] file chat into a folder"),
            None => log::info!("[rail] unfile chat"),
        }
        let id = self.chat_layout_id(chat_id);
        self.sidebar_apply(Op::FileChat { id, folder_id: folder_id.map(str::to_owned) });
    }

    /// `createChatFolder`: add a folder after the project's last one and open its name field;
    /// `chat_id` is filed into it in the same step. `None` without a shared layout.
    pub(crate) fn create_chat_folder(
        &mut self,
        project_id: &str,
        chat_id: Option<&str>,
        tx: &mut rune::Tx,
    ) -> Option<String> {
        let layout = self.session.sidebar.shown()?;
        let last = sidebar_layout::layout_chats(layout, project_id, &[])
            .folders
            .pop()
            .map(|f| f.id);
        let id = crate::ids::uuid();
        log::info!("[rail] add chat folder");
        self.sidebar_apply(Op::AddFolder {
            id: id.clone(),
            project_id: project_id.to_owned(),
            name: NEW_FOLDER_NAME.to_owned(),
            color: None,
            before: None,
            after: last,
        });
        if let Some(chat_id) = chat_id {
            let chat = self.chat_layout_id(chat_id);
            self.sidebar_apply(Op::FileChat { id: chat, folder_id: Some(id.clone()) });
        }
        self.start_rename(crate::rail::Paint::Folder(id.clone()), tx);
        // The collapsed rail draws no folder rows, so its name field could not show: expand the
        // rail to name the folder there.
        if self.rail.collapsed_drawn.get() {
            log::info!("[rail] expand the rail to name the new chat folder");
            self.layout_step(model::shell_layout::Event::SetRailExpanded(serde_json::Value::Bool(true)));
        }
        Some(id)
    }

    /// Fold or unfold a folder's chats, on every device.
    pub(crate) fn set_chat_folder_collapsed(&mut self, folder_id: &str, collapsed: bool) {
        log::info!(
            "[rail] {} chat folder",
            if collapsed { "collapse" } else { "expand" }
        );
        self.sidebar_apply(Op::SetCollapsed {
            target: sidebar_layout::ops::FoldTarget::Folder,
            id: folder_id.to_owned(),
            collapsed,
        });
    }

    /// Delete a folder: its chats go back to the project's list, where they were.
    pub(crate) fn remove_chat_folder(&mut self, folder_id: &str) {
        log::info!("[rail] remove chat folder");
        self.sidebar_apply(Op::RemoveFolder {
            id: folder_id.to_owned(),
        });
    }

    /// `renameChatFolder`: a blank or unchanged name keeps the one the folder has.
    pub(crate) fn rename_chat_folder(&mut self, folder_id: &str, draft: &str) {
        let name = draft.trim();
        let current = self
            .session
            .sidebar
            .shown()
            .and_then(|l| l.folders.get(folder_id))
            .map(|f| f.name.as_str());
        if name.is_empty() || current.is_none_or(|current| current == name) {
            return;
        }
        log::info!("[rail] rename chat folder");
        self.sidebar_apply(Op::UpdateFolder {
            id: folder_id.to_owned(),
            name: Some(name.to_owned()),
            color: None,
        });
    }

    pub(crate) fn reset_chat_position(&mut self, project_id: &str, chat_id: &str) {
        let Some((layout, _, id)) = self.arrange_chats(project_id, chat_id) else { return };
        if sort_locked(&layout, layout.chats.get(&id)) {
            return;
        }
        log::info!("[rail] reset chat position");
        self.sidebar_apply(Op::ResetChatPosition { id });
    }
}

#[cfg(test)]
#[path = "rail_arrange_tests.rs"]
mod tests;
