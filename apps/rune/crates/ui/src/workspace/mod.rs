//! The pane workspace (`components/workspace/`): split panes with their tab bars, the `+`
//! menu, closing tabs (asking first when an editor holds unsaved changes), resizing splits,
//! dragging tabs onto a pane's drop zone or another tab bar, and the drop zone itself.
//!
//! [`Workspace`] is the state the app keeps: the model's pane tree and open files plus the
//! gesture in flight. Its methods are the user's actions; each one runs the model's store
//! (`model::workspace::step`) and marks the record changed. The app reads and writes the
//! record (`model::persistence`) and drains [`Workspace::requests`] for what needs the server.
//! [`view`] draws it for an app state `S` reached through a lens.

mod browser_mark;
mod bulk_close;
mod chat_drag;
mod closing;
mod chrome;
#[cfg(test)]
mod pane_close_props_tests;
#[cfg(test)]
mod context_menu_tests;
mod dnd;
mod tab_scroll;
mod view;

#[cfg(test)]
mod browser_mark_tests;
#[cfg(test)]
mod chat_drag_tests;
#[cfg(test)]
mod chrome_tests;
#[cfg(test)]
mod dnd_tests;
#[cfg(test)]
mod new_tab_menu_tests;
#[cfg(test)]
mod tab_scroll_tests;
#[cfg(test)]
mod tab_switch_tests;

use std::collections::BTreeMap;

use model::persistence::{self, Files, Hydrated, Record};
use model::workspace::{self as store, Event, PaneNode, Position, ProjectWorkspace, Tab};
use model::{Effect, Ids};
use rune::{PointerPress, TextEdit, Tx};

pub use browser_mark::{BrowserTab, TabStop};
pub use bulk_close::BulkClose;
pub use chrome::{open_tab_fill, tab_identity};
use closing::ClosingTab;
pub use chat_drag::ChatDrag;
pub use dnd::{DropTarget, Geometry, Side, zone_at, zone_rect};
pub use view::{ChatTab, ChatTabStatus, Slots, drop_geometry, resized, swapped, view};

/// The key of the agent launcher overlay over `pane` (`role="dialog"`, "Agent launcher").
#[must_use]
pub fn launcher_key(pane: &str) -> String {
    format!("agent-launcher-overlay-{pane}")
}

/// What the workspace asks of the app, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// The `+` menu's "New chat" in this pane.
    NewChat { pane: String },
    /// The `+` menu's "New terminal" in this pane.
    NewTerminal { pane: String },
    /// The `+` menu's "New terminal with" submenu: a terminal on the shell at `shell` (a path).
    NewTerminalWith { pane: String, shell: String },
    /// The `+` menu opened: detect the shells its submenu lists, once.
    DetectShells,
    /// The `+` menu's "New browser tab" in this pane.
    NewBrowser { pane: String },
    /// Write `content` to `path` (the unsaved-changes dialog's Save), then close its tab.
    SaveAndClose { path: String, content: String },
    /// A terminal tab's inline Rename committed this name.
    RenameTerminal { terminal_id: String, name: String },
    /// A terminal tab's Kill Process: kill the PTY and leave the tab open with its exit state.
    KillTerminal { terminal_id: String },
    /// A chat tab's Reload this chat.
    ReloadChat { session_id: String },
    /// A chat tab's Open in new window.
    PopOutChat { session_id: String },
    /// A browser tab's Stop (`BrowserAgentTabStop`): end the agent's browsing for this chat
    /// session until the user's next message.
    StopBrowserAgent { session_id: String },
    /// The bulk-close dialog's Save & Close: save every dirty editor among these tabs, then
    /// close them all. Nothing closes when one save fails. The token ties this request to one
    /// pending dialog, so a late completion from another project cannot close its tabs.
    SaveAndCloseBulk { token: u64, tabs: Vec<Tab> },
    /// The tab in [`Workspace::asks`] was about to close: ask about what is typed in it.
    AskToClose { tab: String },
}

/// A shell the "New terminal with" submenu offers (`ShellInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellChoice {
    pub path: String,
    pub display_name: String,
    /// The shell New terminal opens (marked "Default").
    pub default: bool,
}

/// What the "New terminal with" submenu lists (`useAvailableShells`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shells {
    #[default]
    Detecting,
    Failed,
    Found(Vec<ShellChoice>),
}

/// What the app tells the `+` menu (`NewTabMenu`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewTab {
    /// New chat needs a project with a folder.
    pub chat: bool,
    /// True while a project switch settles (the tree on screen is not the selected
    /// project's): every item is disabled, as React's `useWorkspaceSettled`.
    pub switching: bool,
    /// The New chat, New terminal and New browser tab shortcut labels, shown in the active
    /// pane's menu only.
    pub chat_shortcut: Option<String>,
    pub terminal_shortcut: Option<String>,
    pub browser_shortcut: Option<String>,
    pub shells: Shells,
    /// The key of the launcher composer's field, focused when New chat opens the launcher.
    pub launcher_field: Option<String>,
}

/// A tab's context menu, opened at the window point its secondary press gave.
#[derive(Clone, Debug, PartialEq)]
pub struct TabMenuAt {
    pub pane: String,
    pub tab: String,
    pub at: PointerPress,
}

/// A terminal tab's inline rename (`TerminalTabInline`'s editing input).
pub struct TabRename {
    pub terminal: String,
    pub original: String,
    pub edit: TextEdit,
    /// The input's element key, watched so a blur commits like `onBlur={handleSave}`.
    pub field: String,
    /// The input held focus at least once: before then its model flag starts false.
    pub focus_seen: bool,
}

/// A tab under the pointer, from press to release.
#[derive(Clone, Debug, PartialEq)]
pub struct TabDrag {
    pub tab: String,
    pub source: String,
    /// The pointer in window points.
    pub point: [f32; 2],
    /// Past the 4 pt slop: the tab is being dragged, not pressed.
    pub moving: bool,
    pub target: Option<DropTarget>,
}

/// Pointer travel before a press becomes a drag: rune's click slop (`CLICK_SLOP`, 4 pt).
pub(crate) const SLOP: f32 = 4.0;

/// The press has travelled `(dx, dy)` past the slop: more than `SLOP` on either axis, rune's
/// own per-axis click test (`within_slop`). A drag starts exactly when the release stops
/// counting as a click, so a press never both drags and clicks.
pub fn past_slop(dx: f32, dy: f32) -> bool {
    dx.abs() > SLOP || dy.abs() > SLOP
}

/// A split's shares while its handle is dragged; committed on release.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizing {
    pub split: String,
    /// The shares when the press landed.
    pub start: Vec<f64>,
    pub sizes: Vec<f64>,
}

/// Version 4 UUIDs from a splitmix64 stream, for the pane ids the store mints.
pub struct Uuids(u64);

impl Uuids {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

impl Ids for Uuids {
    fn next_id(&mut self) -> String {
        let (a, b) = (self.next(), self.next());
        let variant = 0x8000 | (b >> 48) & 0x3fff;
        format!(
            "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
            a >> 32,
            (a >> 16) & 0xffff,
            a & 0xfff,
            variant,
            b & 0xffff_ffff_ffff
        )
    }
}

/// A file closed in `project`, which may share the path with a file another project has open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedFile {
    pub project: String,
    pub path: String,
}

pub struct Workspace {
    pub store: store::State,
    pub files: Files,
    /// Open files of the projects whose trees are parked.
    parked_files: BTreeMap<String, Files>,
    /// The visible project's record has been read and its tree is the store's.
    pub ready: bool,
    pub drag: Option<TabDrag>,
    /// A rail chat row being dragged over the panes.
    pub chat_drag: Option<ChatDrag>,
    pub sizing: Option<Sizing>,
    /// The pane whose `+` menu is open.
    pub menu: Option<String>,
    /// The tab context menu open over a tab.
    pub tab_menu: Option<TabMenuAt>,
    /// A terminal tab being renamed inline.
    pub rename: Option<TabRename>,
    /// A bulk close waiting for its aggregate confirmation or saves.
    pub bulk_close: Option<BulkClose>,
    next_bulk_close_token: u64,
    /// What an inline rename edits when its tab closed mid-frame.
    pub spare_rename: TextEdit,
    /// The file whose unsaved-changes dialog is open.
    pub confirm_close: Option<String>,
    confirm_close_pane: Option<String>,
    /// Tabs that close once their file is saved. The user may close others meanwhile.
    closing: Vec<ClosingTab>,
    /// `confirmTerminalClose`: a terminal tab's close asks first. The app keeps it in step
    /// with the setting (on by default).
    pub confirm_terminal_close: bool,
    /// The terminal tab whose close waits for "Close Terminal" (`closeConfirmTerminal`).
    pub confirm_terminal: Option<String>,
    /// The tab that holds words nobody has saved, which the app keeps in step. Closing it asks the
    /// app, and closing others leaves it open.
    pub asks: Option<String>,
    pub requests: Vec<Request>,
    /// Files closed since the app last took them. Their unsaved text was discarded (Discard,
    /// Don't Save) or already written, so a save that project still holds for one must not
    /// write. A project switch parks its files instead of closing them.
    pub closed_files: Vec<ClosedFile>,
    /// Parked projects whose record changed off screen, for the app to write.
    pub parked_changed: Vec<String>,
    /// Log lines the store produced, for the app to write.
    pub logs: Vec<Effect>,
    /// Bumped by every change the record could see.
    pub revision: u64,
    /// Bumped when a tab or the launcher is asked for, the one already in front included, so a
    /// page drawn over the panes knows to leave.
    pub opened: u64,
    /// The active tab each pane was last revealed to, so a change scrolls it into view once.
    seen_active_tabs: BTreeMap<String, Option<String>>,
    ids: Box<dyn Ids>,
}

/// Whether an event puts a tab or the launcher in front.
fn opens(event: &Event) -> bool {
    matches!(
        event,
        Event::ShowAgentLauncher(..)
            | Event::SplitPane(..)
            | Event::AddTabToPane(..)
            | Event::SetActiveTab(..)
            | Event::AddTerminalTab(..)
            | Event::AddEditorTab(..)
            | Event::AddBrowserTab(..)
            | Event::AddAgentChatTab(..)
            | Event::AddGitTab(..)
            | Event::AddGitHistoryTab(..)
            | Event::AddGithubItemTab(..)
            | Event::AddDiffTab(..)
            | Event::AddCommitDiffTab(..)
            | Event::AddCanvasTab(..)
            | Event::AddAutomationsTab(..)
            | Event::AddCrewGroupTab(..)
            | Event::AddCrewPageTab(..)
    )
}

impl Workspace {
    pub fn new(mut ids: Box<dyn Ids>) -> Self {
        Self {
            store: store::State::new(ids.as_mut()),
            files: Files::default(),
            parked_files: BTreeMap::new(),
            ready: false,
            drag: None,
            chat_drag: None,
            sizing: None,
            menu: None,
            tab_menu: None,
            rename: None,
            bulk_close: None,
            next_bulk_close_token: 1,
            spare_rename: TextEdit::new(""),
            confirm_close: None,
            confirm_close_pane: None,
            closing: Vec::new(),
            confirm_terminal_close: true,
            confirm_terminal: None,
            asks: None,
            requests: Vec::new(),
            closed_files: Vec::new(),
            parked_changed: Vec::new(),
            logs: Vec::new(),
            revision: 0,
            opened: 0,
            seen_active_tabs: BTreeMap::new(),
            ids,
        }
    }

    /// The tree on screen.
    #[must_use]
    pub fn tree(&self) -> &ProjectWorkspace {
        &self.store.tree
    }

    #[must_use]
    pub fn project(&self) -> Option<&str> {
        Some(self.store.active_project_id.as_str()).filter(|id| !id.is_empty())
    }

    /// Whether `project_id` has a parked tree, so it shows without reading its record.
    #[must_use]
    pub fn has_tree(&self, project_id: &str) -> bool {
        self.store.parked_trees.contains_key(project_id)
    }

    pub fn ids(&mut self) -> &mut dyn Ids {
        self.ids.as_mut()
    }

    /// Run one store action and follow it with the open-file list.
    pub fn step(&mut self, event: Event) -> store::Out {
        self.opened += u64::from(opens(&event));
        let before = self.closing_panes();
        let renamed = match &event {
            Event::RenameEditorTab(from, to) if from != to => Some((from.clone(), to.clone())),
            _ => None,
        };
        let out = store::step(&mut self.store, event, self.ids.as_mut());
        if let Some((from, to)) = renamed {
            self.rename_closing(&from, &to);
        } else {
            self.follow_closing(&before);
        }
        self.logs.extend(out.effects.iter().cloned());
        self.files.follow(&self.store.tree);
        self.revision += 1;
        out
    }

    /// Show `project_id`: its parked tree, else the tree its record holds (`hydrated`).
    pub fn activate(&mut self, project_id: &str, hydrated: Option<Hydrated>) {
        let leaving = self.project().map(str::to_owned);
        let switching = leaving.as_deref().is_some_and(|id| id != project_id);
        if switching && let Some(leaving) = leaving {
            let files = std::mem::take(&mut self.files);
            self.parked_files.insert(leaving, files);
        }
        let (tree, files) = match hydrated {
            Some(Hydrated { tree, files, .. }) => (Some(tree), files),
            None => (
                None,
                self.parked_files.remove(project_id).unwrap_or_default(),
            ),
        };
        self.files = files;
        self.drag = None;
        self.chat_drag = None;
        self.sizing = None;
        self.menu = None;
        self.confirm_close = None;
        self.confirm_close_pane = None;
        self.confirm_terminal = None;
        if switching {
            // How a save ends isn't told once its project is left: its tab stays open.
            self.closing.clear();
            self.bulk_close = None;
        }
        self.step(Event::ActivateProject(project_id.to_owned(), tree));
        self.step(Event::HideAgentLauncher);
        self.seen_active_tabs.clear();
        self.ready = true;
    }

    /// The record of the visible project.
    #[must_use]
    pub fn record(&self) -> Option<Record> {
        self.ready
            .then(|| persistence::record(&self.store.tree, &self.files))
    }

    /// Press on a tab: it becomes its pane's active tab and the pane the active pane.
    pub fn select(&mut self, pane: &str, tab: &str) {
        self.step(Event::SetActiveTab(pane.to_owned(), tab.to_owned()));
        self.step(Event::SetActivePane(pane.to_owned()));
    }

    /// Reveal every pane's newly active tab inside its own overflowing strip (`scrollIntoView`
    /// on `activeTabId` changes). The app calls this each poll; the first tree counts as new.
    pub fn reveal_active_tabs(&mut self, tx: &mut Tx) {
        let mut now = BTreeMap::new();
        for leaf in store::leaves(&self.store.tree.root) {
            now.insert(leaf.id.clone(), leaf.active_tab_id.clone());
        }
        let before = std::mem::replace(&mut self.seen_active_tabs, now.clone());
        for (pane, tab) in now {
            let Some(tab) = tab else { continue };
            if before.get(&pane) != Some(&Some(tab.clone())) {
                tx.scroll_into_view_in(format!("tab-scroll-{pane}"), format!("tab-{tab}"));
            }
        }
    }

    pub fn focus_pane(&mut self, pane: &str) {
        if self.store.tree.active_pane_id != pane {
            self.step(Event::SetActivePane(pane.to_owned()));
        }
    }

    fn tab(&self, tab_id: &str) -> Option<Tab> {
        store::find_pane_containing_tab(&self.store.tree.root, tab_id).and_then(|leaf| {
            leaf.tabs.iter().find(|tab| tab.id() == tab_id).cloned()
        })
    }

    fn tab_in(&self, pane: Option<&str>, tab_id: &str) -> Option<Tab> {
        match pane {
            Some(p) => store::leaves(&self.store.tree.root)
                .into_iter()
                .find(|leaf| leaf.id == p)
                .and_then(|leaf| leaf.tabs.iter().find(|tab| tab.id() == tab_id).cloned()),
            None => self.tab(tab_id),
        }
    }

    /// The tab bar's close: an editor with unsaved changes asks first, and so does a terminal
    /// while `confirm_terminal_close` is on (`handleCloseTerminal`).
    pub fn close(&mut self, tab_id: &str) {
        self.close_opt(None, tab_id);
    }

    /// Closes `tab_id` inside `pane` specifically so a duplicate tab in another pane stays open.
    pub fn close_in_pane(&mut self, pane: &str, tab_id: &str) {
        self.close_opt(Some(pane), tab_id);
    }

    fn close_opt(&mut self, pane: Option<&str>, tab_id: &str) {
        let Some(tab) = self.tab_in(pane, tab_id) else {
            return;
        };
        if self.asks.as_deref() == Some(tab_id) {
            self.requests.push(Request::AskToClose { tab: tab_id.to_owned() });
            return;
        }
        if matches!(tab, Tab::Terminal { .. }) && self.confirm_terminal_close {
            self.confirm_terminal = Some(tab_id.to_owned());
            return;
        }
        if let Tab::Editor { file_path, .. } = &tab
            && self.files.get(file_path).is_some_and(|f| f.needs_attention())
        {
            let first = || store::find_pane_containing_tab(&self.store.tree.root, tab_id).map(|leaf| leaf.id.clone());
            self.confirm_close_pane = pane.map(str::to_owned).or_else(first);
            self.confirm_close = Some(file_path.clone());
            return;
        }
        self.close_now(pane, &tab);
    }

    fn close_now(&mut self, pane: Option<&str>, tab: &Tab) {
        // A pane emptied by the close collapses and hands focus to its sibling; a close in a
        // pane that was not the active one keeps the active pane where it is.
        let active = self.store.tree.active_pane_id.clone();
        let _ = match pane {
            Some(p) => self.step(Event::CloseTab(p.to_owned(), tab.id().to_owned())),
            None => self.step(Event::RemoveTab(tab.id().to_owned())),
        };
        if let Tab::Editor { file_path, .. } = tab
            && self.tab(&store::editor_tab_id(file_path)).is_none()
        {
            self.close_file(file_path);
        }
        let still_there = store::leaves(&self.store.tree.root).iter().any(|leaf| leaf.id == active);
        if still_there && self.store.tree.active_pane_id != active {
            self.step(Event::SetActivePane(active));
        }
    }

    fn close_editor(&mut self, path: &str, pane: Option<&str>) {
        let id = store::editor_tab_id(path);
        match self.tab_in(pane, &id) {
            Some(tab) => self.close_now(pane, &tab),
            None if self.tab(&id).is_none() => self.close_file(path),
            None => {}
        }
    }

    fn close_file(&mut self, path: &str) {
        self.files.close(path);
        self.closed_files.push(ClosedFile { project: self.store.active_project_id.clone(), path: path.to_owned() });
    }

    /// The explorer deleted `path`: one of its editor tabs closes without asking, and the last
    /// one closes the file (`closeFile`), so a save a rename still holds for it never writes.
    pub fn close_deleted(&mut self, path: &str) {
        if let Some(tab) = self.tab(&store::editor_tab_id(path)) {
            self.close_now(None, &tab);
        }
    }

    /// An explorer rename that answered after `project` was left: its parked tabs and open
    /// files follow the rename (`renameOpenFile`); `moved` maps a path to where it went.
    pub fn rename_parked(&mut self, project: &str, moved: impl Fn(&str) -> Option<String>) {
        let Some(tree) = self.store.parked_trees.remove(project) else {
            return;
        };
        let mut parked = store::State { active_project_id: project.to_owned(), parked_trees: BTreeMap::new(), tree };
        let files = self.parked_files.entry(project.to_owned()).or_default();
        let mut paths: Vec<String> = files.open.iter().map(|f| f.file_path.clone()).collect();
        for leaf in store::leaves(&parked.tree.root) {
            for tab in &leaf.tabs {
                if let Tab::Editor { file_path, .. } = tab
                    && !paths.contains(file_path)
                {
                    paths.push(file_path.clone());
                }
            }
        }
        for path in paths {
            let Some(to) = moved(&path) else { continue };
            files.open.retain(|f| f.file_path != to);
            if let Some(file) = files.open.iter_mut().find(|f| f.file_path == path) {
                file.file_path.clone_from(&to);
            }
            let out = store::step(&mut parked, Event::RenameEditorTab(path, to), self.ids.as_mut());
            self.logs.extend(out.effects);
        }
        files.follow(&parked.tree);
        self.store.parked_trees.insert(project.to_owned(), parked.tree);
        if !self.parked_changed.iter().any(|p| p == project) {
            self.parked_changed.push(project.to_owned());
        }
    }

    /// The record of a parked project, as [`Self::record`] is the visible one's.
    #[must_use]
    pub fn parked_record(&self, project: &str) -> Option<Record> {
        let tree = self.store.parked_trees.get(project)?;
        let empty = Files::default();
        Some(persistence::record(tree, self.parked_files.get(project).unwrap_or(&empty)))
    }

    /// The unsaved-changes dialog's Discard.
    pub fn discard_and_close(&mut self) {
        let pane = self.confirm_close_pane.take();
        if let Some(path) = self.confirm_close.take() {
            self.close_editor(&path, pane.as_deref());
        }
    }

    /// "Close Terminal"'s Close: the terminal tab goes (its PTY is released with it).
    pub fn close_terminal_confirmed(&mut self) {
        if let Some(tab) = self.confirm_terminal.take().and_then(|id| self.tab(&id)) {
            self.close_now(None, &tab);
        }
    }

    pub fn cancel_terminal_close(&mut self) {
        self.confirm_terminal = None;
    }

    pub fn cancel_close(&mut self) {
        self.confirm_close = None;
        self.confirm_close_pane = None;
    }

    /// Open a tab's context menu. Opening it activates the tab, as the press that opened it did.
    pub fn open_tab_menu(&mut self, pane: &str, tab: &str, at: PointerPress) {
        self.end_rename(true);
        self.select(pane, tab);
        self.tab_menu = Some(TabMenuAt { pane: pane.to_owned(), tab: tab.to_owned(), at });
    }

    /// Start a terminal tab's inline rename with its whole name selected.
    pub fn start_rename(&mut self, terminal: &str, current: &str) {
        self.end_rename(true);
        let mut edit = TextEdit::new(current);
        edit.anchor = 0;
        edit.focus = current.len();
        let tab_id = store::leaves(&self.store.tree.root)
            .iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .find(|tab| matches!(tab, Tab::Terminal { terminal_id, .. } if terminal_id == terminal))
            .map(|tab| tab.id().to_owned())
            .unwrap_or_else(|| format!("term-{terminal}"));
        self.rename = Some(TabRename {
            terminal: terminal.to_owned(),
            original: current.to_owned(),
            edit,
            field: format!("tab-rename-{tab_id}"),
            focus_seen: false,
        });
    }

    /// Return commits a non-blank, changed name (`renameTerminal`); Escape cancels.
    pub fn end_rename(&mut self, commit: bool) {
        let Some(rename) = self.rename.take() else { return };
        let name = rename.edit.text.trim();
        if commit && !name.is_empty() && name != rename.original {
            self.requests.push(Request::RenameTerminal { terminal_id: rename.terminal, name: name.to_owned() });
        }
    }

    /// Reconcile the inline rename with keyboard focus after input has run. Once the field
    /// has held focus, leaving it commits through the same path as Return.
    pub fn sync_rename_focus(&mut self, focused: Option<&str>) -> bool {
        let Some(rename) = &mut self.rename else { return false };
        let field = Some(rename.field.as_str());
        if rename.edit.focused && focused == field {
            rename.focus_seen = true;
        }
        if !rename.focus_seen || (rename.edit.focused && focused == field) {
            return false;
        }
        self.end_rename(true);
        true
    }

    /// `showAgentLauncher`: the launcher over `pane` (a pane with no tab shows it already).
    pub fn show_launcher(&mut self, pane: &str) {
        self.menu = None;
        self.step(Event::ShowAgentLauncher(pane.to_owned()));
    }

    /// `hideAgentLauncher`; true when one was open.
    pub fn hide_launcher(&mut self) -> bool {
        if self.store.tree.agent_launcher_pane_id.is_none() {
            return false;
        }
        self.step(Event::HideAgentLauncher);
        true
    }

    /// The pane the launcher overlay covers: one with tabs (an empty pane's launcher is its
    /// content, not an overlay).
    #[must_use]
    pub fn launcher_pane(&self) -> Option<&str> {
        let pane = self.store.tree.agent_launcher_pane_id.as_deref()?;
        store::find_leaf(&self.store.tree.root, pane)
            .filter(|leaf| !leaf.tabs.is_empty())
            .map(|_| pane)
    }

    pub fn new_tab(&mut self, request: Request) {
        self.menu = None;
        self.requests.push(request);
    }

    /// Commit a split handle's drag.
    pub fn resize(&mut self, split: &str, sizes: Vec<f64>) {
        self.step(Event::UpdatePaneSizes(split.to_owned(), sizes, None));
    }

    pub fn toggle_fullscreen(&mut self, pane: &str) {
        self.step(Event::TogglePaneFullscreen(pane.to_owned()));
    }

    /// Release a dragged tab over `target`: a zone splits or joins the pane, its own tab bar
    /// reorders it. `WorkspaceTabBar` lands only chat drags on another pane's bar, so a tab
    /// dropped there stays put.
    pub fn drop_tab(&mut self, tab: &str, source: &str, target: &DropTarget) {
        match target {
            DropTarget::Zone { pane, position } => {
                if *position == Position::Center {
                    self.step(Event::MoveTabToPane(tab.into(), source.into(), pane.clone()));
                } else {
                    self.step(Event::MoveTabToNewSplit(
                        tab.into(),
                        source.into(),
                        pane.clone(),
                        *position,
                    ));
                }
            }
            DropTarget::Bar {
                pane,
                at: Some((over, side)),
            } if pane == source => self.reorder(source, tab, over, *side),
            DropTarget::Bar { .. } => {}
        }
    }

    /// `handleTabReorder`: move `tab` before or after `over` in `pane`.
    fn reorder(&mut self, pane: &str, tab: &str, over: &str, side: Side) {
        if tab == over {
            return;
        }
        let Some(leaf) = store::find_leaf(&self.store.tree.root, pane) else {
            return;
        };
        let mut order: Vec<String> = leaf.tabs.iter().map(|t| t.id().to_owned()).collect();
        let (Some(from), Some(to)) = (
            order.iter().position(|id| id == tab),
            order.iter().position(|id| id == over),
        ) else {
            return;
        };
        let moved = order.remove(from);
        let mut insert = if from < to { to - 1 } else { to };
        if side == Side::After {
            insert += 1;
        }
        order.insert(insert, moved);
        self.step(Event::ReorderTabsInPane(pane.to_owned(), order));
    }

    /// The leaves on screen: the fullscreen one alone, else every leaf.
    #[must_use]
    pub fn leaf_count(&self) -> usize {
        store::leaves(&self.store.tree.root).len()
    }

    #[must_use]
    pub fn root(&self) -> &PaneNode {
        &self.store.tree.root
    }
}
