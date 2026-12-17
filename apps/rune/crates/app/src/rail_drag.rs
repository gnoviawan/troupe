//! Dragging a rail chat row onto the panes (`RailProjectChats`' `onDragChat` with
//! `usePaneDnd`'s chat payload): past the 4 pt slop the row dims to half and shrinks to 0.98
//! (not under Reduce Motion), the panes' drop zones light up under the pointer, and the
//! release places the chat (`openAgentChatPlaced` with the pane and zone). Escape, a lost
//! focus or a drop outside every pane places nothing, and a press that dragged opens nothing.
//! Only the open project's rows drag (`canDrag={isOpenProject}`).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::chats::Chat;
use rune::{Drag, El, Phase, Tx};
use ui::workspace::Geometry;

use crate::State;
use crate::rail_arrange::{DropEdge, drop_edge};

/// Where a dragged chat would land among its project's rows: above or below `target`, or
/// into the folder `target` names (`into_folder`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChatDrop {
    pub project: String,
    pub target: String,
    pub edge: DropEdge,
    pub into_folder: bool,
}

/// What a rail chat drag reads from the last frame, and the chat peek it left.
#[derive(Default)]
pub struct RailDrag {
    /// The panes' rects from the last layout (none when the workspace was not drawn).
    pub geometry: RefCell<Rc<Geometry>>,
    /// Reduce Motion, as the last frame drew it: the dragged row only dims.
    pub still: Cell<bool>,
    /// The last frame drew the desktop layout. The phone's rail sits over the panes and its
    /// rows scroll under a touch, so they do not drag.
    pub desktop: Cell<bool>,
    /// The project whose chat peek a drag started in. Its panel stays mounted, unseen, until
    /// the drag ends, so the row keeps the pointer (an unmounted source would cancel it).
    pub from_peek: Option<String>,
    /// That peek showed all its chats ("Show N more" pressed). Closing the peek resets its
    /// expansion, so the retained panel keeps it here, or a row past the first few would go.
    pub from_peek_all: bool,
    /// The rail's chat rows (not the peek's) from the last layout, by chat id, for the drop.
    /// Layout reports only add and update rects, so a row that went away keeps its last one.
    pub chat_rows: BTreeMap<String, (String, [f32; 4])>,
    /// The rail's chat folder rows from the last layout, by folder id, for a drop into one.
    pub folder_rows: BTreeMap<String, (String, [f32; 4])>,
    /// The chat and folder rows the rail's lists drew when they were last built. A row's rect
    /// stays in `chat_rows` / `folder_rows` after the row goes (Show less, a folded folder, the
    /// filter), as nothing reports an unmount, and comes back unreported if the row does with
    /// the same rect; so the maps keep it and only drawn rows take a drop.
    pub drawn_chats: RefCell<BTreeSet<String>>,
    pub drawn_folders: RefCell<BTreeSet<String>>,
    /// The row the dragged chat is over, and its half: the insertion line shows there and the
    /// release reorders instead of placing the chat in a pane.
    pub drop: Option<ChatDrop>,
}

impl RailDrag {
    /// The lists are being built again: forget which rows they drew.
    pub(crate) fn clear_drawn(&self) {
        self.drawn_chats.borrow_mut().clear();
        self.drawn_folders.borrow_mut().clear();
    }

    /// A chat row of the rail's lists (not the peek's) is drawn.
    pub(crate) fn chat_drawn(&self, id: &str) {
        self.drawn_chats.borrow_mut().insert(id.to_owned());
    }

    /// A chat folder row of the rail's lists (not the peek's) is drawn.
    pub(crate) fn folder_drawn(&self, id: &str) {
        self.drawn_folders.borrow_mut().insert(id.to_owned());
    }

    /// Whether the retained chat peek still lists every chat.
    pub(crate) fn peek_shows_all(&self) -> bool {
        self.from_peek.is_some() && self.from_peek_all
    }
}

/// Whether `chat`'s row drags: it belongs to the open project.
pub(crate) fn can_drag(s: &State, chat: &Chat) -> bool {
    chat.project_id.as_deref().is_some_and(|p| s.active_project().is_some_and(|a| a.id == p))
}

/// `row` with the chat drag: the handler, and the dragged look while it is the row in flight.
/// `peek` is true for a row in the collapsed rail's chat peek.
pub(crate) fn draggable(s: &State, chat: &Chat, peek: bool, row: El) -> El {
    if !s.rail.drag.desktop.get() || !can_drag(s, chat) {
        return row;
    }
    let mut row = row;
    if s.session.workspace.dragged_chat() == Some(chat.session_id.as_str()) {
        row = row.opacity(0.5);
        if !s.rail.drag.still.get() {
            row = row.scale(0.98);
        }
    }
    let id = chat.session_id.clone();
    let peek_project = chat.project().map(str::to_owned).filter(|_| peek);
    row.on_drag(move |s: &mut State, d: &mut Drag, _tx: &mut Tx| s.rail_chat_drag(&id, peek_project.as_deref(), d))
}

/// A rail chat row's rect from the last layout (`project` is the chat's), for the drop.
pub(crate) fn watch_chat_row(s: &mut State, id: &str, project: &str, rect: [f32; 4], tx: &mut Tx) {
    if s.rail.drag.chat_rows.get(id).is_none_or(|(p, r)| p != project || *r != rect) {
        s.rail.drag.chat_rows.insert(id.to_owned(), (project.to_owned(), rect));
    }
    tx.live_only();
}

/// A rail chat folder row's rect from the last layout (`project` is the folder's), for a drop.
pub(crate) fn watch_folder_row(
    s: &mut State,
    id: &str,
    project: &str,
    rect: [f32; 4],
    tx: &mut Tx,
) {
    if s.rail
        .drag
        .folder_rows
        .get(id)
        .is_none_or(|(p, r)| p != project || *r != rect)
    {
        s.rail
            .drag
            .folder_rows
            .insert(id.to_owned(), (project.to_owned(), rect));
    }
    tx.live_only();
}

fn inside(point: [f32; 2], [x, y, w, h]: [f32; 4]) -> bool {
    point[0] >= x && point[0] <= x + w && point[1] >= y && point[1] <= y + h
}

impl State {
    /// The row under `point` that the dragged chat could drop on, with the half it is in, or
    /// the folder row of its project it would be filed into.
    fn chat_drop_at(&self, dragged: &str, point: [f32; 2]) -> Option<ChatDrop> {
        let (project, _) = self.rail.drag.chat_rows.get(dragged)?;
        // A rect a deleted folder left from an older frame takes nothing.
        let held = |id: &str| self.session.sidebar.shown().and_then(|l| l.folders.get(id)).is_some_and(|f| f.project_id == *project);
        let drawn_folders = self.rail.drag.drawn_folders.borrow();
        let drawn_chats = self.rail.drag.drawn_chats.borrow();
        let into = self.rail.drag.folder_rows.iter().find_map(|(id, (row_project, rect))| {
            (inside(point, *rect) && drawn_folders.contains(id) && row_project == project && held(id) && self.chat_arrange(project, dragged).is_some()).then(|| ChatDrop {
                project: project.clone(),
                target: id.clone(),
                edge: DropEdge::After,
                into_folder: true,
            })
        });
        into.or_else(|| {
            self.rail.drag.chat_rows.iter().find_map(|(id, (row_project, rect))| {
                (inside(point, *rect) && drawn_chats.contains(id) && row_project == project && self.chat_takes_drop(project, id, dragged)).then(|| ChatDrop {
                    project: project.clone(),
                    target: id.clone(),
                    edge: drop_edge(point[1], *rect),
                    into_folder: false,
                })
            })
        })
    }

    /// One phase of a rail chat row's drag.
    pub(crate) fn rail_chat_drag(&mut self, session_id: &str, peek_project: Option<&str>, d: &Drag) {
        let point = d.window_point();
        match d.phase {
            Phase::Down => self.session.workspace.begin_chat_drag(session_id, point),
            Phase::Move => {
                let geometry = Rc::clone(&self.rail.drag.geometry.borrow());
                let began = self.session.workspace.move_chat_drag(point, [d.dx, d.dy], &geometry);
                if self.session.workspace.dragged_chat().is_some() {
                    self.rail.drag.drop = self.chat_drop_at(session_id, point);
                }
                if began {
                    log::info!("[rail] {}drag chat", if peek_project.is_some() { "peek " } else { "" });
                    // A drag from the collapsed rail closes its peek (`closePeekAfterDragStart`).
                    if self.rail.collapsed_drawn.get() {
                        self.rail.drag.from_peek = peek_project.map(str::to_owned);
                        self.rail.drag.from_peek_all = self.rail.peek.shown_all();
                        self.rail.peek.close();
                    }
                }
            }
            Phase::Up => {
                self.rail.drag.from_peek = None;
                self.rail.drag.from_peek_all = false;
                if let Some(drop) = self.rail.drag.drop.take()
                    && !d.cancelled()
                {
                    // Released over a row of its own list: reorder (or file into the folder),
                    // place nothing in a pane.
                    self.session.workspace.end_chat_drag(true);
                    if drop.into_folder {
                        self.file_chat(session_id, Some(&drop.target));
                    } else {
                        self.drop_chat(&drop.project, session_id, &drop.target, drop.edge);
                    }
                    return;
                }
                match self.session.workspace.end_chat_drag(d.cancelled()) {
                    Some((session, pane, position)) => self.open_chat_placed(&session, &pane, position, "pane-dnd"),
                    None if d.cancelled() => log::info!("[rail] chat drag cancelled"),
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "rail_drag_tests.rs"]
mod tests;
