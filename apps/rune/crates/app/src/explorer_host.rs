//! The explorer's effects on the host and the workspace: folders list through `GET /fs/ls`,
//! creates, renames and deletes post to `/fs/write`, `/fs/mkdir`, `/fs/rename` and
//! `/fs/delete`; a file opens in an editor tab, a rename follows open tabs and a delete closes
//! them; a file dragged onto a pane opens there (`usePaneDnd`'s file drop).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::OnceLock;

use client::http::{HttpError, HttpRequest, Method};
use model::Level;
use model::explorer::search::{Content, Request, parse_file_names};
use model::explorer::{Effect, Entry, Event, Kind, Op};
use model::workspace::{Direction, Position, Tab};
use rune::{Cx, Phase};
use serde_json::{Value, json};
use ui::explorer::{FileDrag, Hooks};
use ui::overlay::ToastKind;
use ui::workspace::{DropTarget, Geometry, TabDrag};

use crate::State;
use crate::host::Fetch;

/// `toastExpandFailed` (`use-explorer-entry-flows.ts:46`).
pub(crate) const TARGET_FAILED: &str = "Could not open the target directory";
pub(crate) const TARGET_FAILED_BODY: &str = "The folder could not be expanded. Try again once the tree is loaded.";

#[derive(Default)]
pub struct ExplorerHost {
    /// The panes' rects from the last frame, for a file drag to test (the workspace view keeps
    /// its own copy private).
    geometry: RefCell<Geometry>,
    /// The root and git status revision the explorer's decorations were built from. Every poll
    /// asks, so it compares the revision, not the status list (thousands of rows in a busy tree).
    decorated: Option<(String, u64)>,
    /// The inline name field has held focus, so the next focus elsewhere cancels it.
    name_focused: bool,
    /// The new root's git status read, held while a git write runs.
    status_due: bool,
    /// The project whose saved open folders the tree opened again.
    restored: Option<String>,
}

/// The desktop shell's openers for the row menu: a file in its default app, and a row shown
/// in the system file manager. Unset on the web, where React leaves those items out.
/// Both open a path on this machine, so they are offered only while the active host is the
/// local server ([`State::host_is_local`]); React gates them with `isTauriContext()`, where the
/// server is always local.
#[derive(Clone, Copy)]
pub struct Openers {
    pub open_external: fn(&str) -> Result<(), String>,
    pub reveal: fn(&str) -> Result<(), String>,
}

static OPENERS: OnceLock<Openers> = OnceLock::new();

/// Sets the desktop openers; call before the app runs.
pub fn set_openers(openers: Openers) {
    let _ = OPENERS.set(openers);
}

pub(crate) fn local_openers_offered(s: &State) -> bool {
    openers_offered(OPENERS.get().is_some(), s.host_is_local())
}

pub(crate) fn hooks(s: &State) -> Hooks<State> {
    let desktop = local_openers_offered(s);
    Hooks {
        file_drag,
        open_terminal,
        open_external: desktop.then_some(open_external as fn(&mut State, &str)),
        reveal: desktop.then_some(reveal as fn(&mut State, &str)),
        open_match,
    }
}

/// Whether the row menu offers the desktop openers: the desktop shell set them, and the
/// server's files are on this machine.
pub(crate) fn openers_offered(set: bool, host_is_local: bool) -> bool {
    set && host_is_local
}

/// `openMatch`: the file opens with the caret on the match's line; a Markdown file opens as
/// source so the line shows.
fn open_match(s: &mut State, path: &str, line: usize) {
    s.session.explorer.step(Event::Select(path.to_owned()));
    s.open_file(path);
    if ui::editor::is_markdown(path) {
        s.session.editors.set_preview(path, false);
        if let Some(file) = s.session.workspace.files.open.iter_mut().find(|f| f.file_path == path) {
            file.view_mode = model::persistence::ViewMode::Code;
        }
    }
    // Only a file that opens as text takes the caret (an image or a canvas has no doc).
    if ui::viewers::viewer_for_path(path).is_none() && !ui::canvas::is_canvas_doc_path(path) {
        s.session.editors.reveal_line(path, line);
    }
    s.run_explorer_effects();
}

/// `openWithExternal`.
pub(crate) fn open_external(s: &mut State, path: &str) {
    if !s.host_is_local() {
        log::warn!("[explorer] open with external app ignored: the active host is not this machine");
        return;
    }
    if let Some(o) = OPENERS.get()
        && let Err(e) = (o.open_external)(path)
    {
        log::warn!("[explorer] open with external app failed: {e}");
        s.toasts.push(s.now, ToastKind::Error, format!("Failed to open file: {e}"), None);
    }
}

/// `showInFileManager`.
pub(crate) fn reveal(s: &mut State, path: &str) {
    if !s.host_is_local() {
        log::warn!("[explorer] reveal in file manager ignored: the active host is not this machine");
        return;
    }
    if let Some(o) = OPENERS.get()
        && let Err(e) = (o.reveal)(path)
    {
        log::warn!("[explorer] reveal in file manager failed: {e}");
        s.toasts.push(s.now, ToastKind::Error, format!("Failed to reveal in file manager: {e}"), None);
    }
}

pub(crate) fn get(s: &State) -> &ui::explorer::Explorer {
    &s.session.explorer
}

pub(crate) fn lens(s: &mut State) -> &mut ui::explorer::Explorer {
    &mut s.session.explorer
}

impl State {
    /// Follows the visible project's folder (reading its git status, as the decorations hook
    /// does on a new root), rebuilds the git decorations when the status changed, runs a
    /// typed search once its debounce is over, then runs what the explorer asked. Returns
    /// when the search's debounce ends.
    pub(crate) fn sync_explorer(&mut self) -> Option<f64> {
        let root = self.active_project().and_then(|p| p.path.clone());
        self.session.explorer.tree.fold_case = self.server_folds_case(root.as_deref());
        if self.session.explorer.tree.root != root {
            self.session.explorer.step(Event::Root(root.clone()));
            self.session.explorer_host.restored = None;
            self.session.explorer_host.decorated = None;
            self.session.explorer_host.status_due = root.is_some();
        }
        // A git write in flight holds the index; the read runs once it settles.
        if self.session.explorer_host.status_due && !self.session.git.mutating {
            self.session.explorer_host.status_due = false;
            if let Some(root) = &root {
                self.git_step(model::git::Event::RefreshStatus(root.clone()));
            }
        }
        self.sync_open_folders(root.as_deref());
        self.decorate();
        let now = self.now * 1000.0;
        let typed = self.session.explorer.query.text.clone();
        self.session.explorer.tree.search.set_query(typed, now);
        for request in self.session.explorer.tree.search.tick(root.as_deref(), now) {
            self.search(request);
        }
        self.run_explorer_effects();
        self.session.explorer.tree.search.due.map(|due| due / 1000.0)
    }

    /// `restoreExpandedDirs` once the visible project's record is in; from then on the
    /// record's `expandedDirs` follows the folders opened and closed.
    fn sync_open_folders(&mut self, root: Option<&str>) {
        self.note_open_folders();
        let Some(project) = self.session.workspace.project().map(str::to_owned) else { return };
        let showing = self.active_project().is_some_and(|p| p.id == project);
        if !self.session.workspace.ready || !showing || root.is_none() || self.session.explorer.tree.root.as_deref() != root {
            return;
        }
        if self.session.explorer_host.restored.as_deref() == Some(project.as_str()) {
            return;
        }
        self.session.explorer_host.restored = Some(project);
        let saved = self.session.workspace.files.expanded_dirs.clone();
        if !saved.is_empty() {
            log::info!("[explorer] opening {} saved folders", saved.len());
        }
        let fx = self.session.explorer.tree.restore_open(&saved);
        self.session.explorer.effects.extend(fx);
        self.session.workspace.files.expanded_dirs = self.session.explorer.tree.open_dirs();
    }

    /// Copies the tree's open folders into the shown project's record entry, while the tree
    /// is still that project's: its folder, its saved folders opened. A switch calls this
    /// before it saves the project it leaves.
    pub(crate) fn note_open_folders(&mut self) {
        let Some(project) = self.session.workspace.project() else { return };
        if !self.session.workspace.ready || self.session.explorer_host.restored.as_deref() != Some(project) {
            return;
        }
        let root = self.session.projects.store.projects.iter().find(|p| p.id == project).and_then(|p| p.path.as_deref());
        if root.is_none() || self.session.explorer.tree.root.as_deref() != root {
            return;
        }
        let open = self.session.explorer.tree.open_dirs();
        if open != self.session.workspace.files.expanded_dirs {
            self.session.workspace.files.expanded_dirs = open;
            self.session.workspace.revision += 1;
        }
    }

    /// `onBlur={onCancel}` on the inline New File, New Folder and Rename field. The field
    /// must have held focus first: opening it focuses the field on the next frame, and a
    /// blur before that must not cancel the input it just opened. True when it cancelled.
    pub(crate) fn explorer_name_blur(&mut self, focused: Option<&str>) -> bool {
        if self.session.explorer.tree.inline.is_none() {
            self.session.explorer_host.name_focused = false;
            return false;
        }
        if focused == Some(ui::explorer::NAME_KEY) || focused == Some(ui::explorer::PHONE_NAME_KEY) {
            self.session.explorer_host.name_focused = true;
            return false;
        }
        if !self.session.explorer_host.name_focused {
            return false;
        }
        self.session.explorer_host.name_focused = false;
        log::info!("[explorer] the name field lost focus; cancelling");
        self.session.explorer.step(model::explorer::Event::CancelInline);
        true
    }

    /// The link came back: a root that never loaded, or whose last read failed, lists again.
    /// A root that is loading or already listed is left alone, so a live link does not loop.
    pub(crate) fn explorer_retry_root(&mut self) {
        let Some(root) = self.session.explorer.tree.root.clone() else { return };
        let retry = match self.session.explorer.tree.listings.get(&root) {
            Some(model::explorer::Listing::Ready(_) | model::explorer::Listing::Loading) => false,
            _ => true,
        };
        if !retry {
            return;
        }
        log::info!("[explorer] the link is live; retrying the root folder");
        self.session.explorer.tree.listings.insert(root.clone(), model::explorer::Listing::Loading);
        self.session.explorer.effects.push(model::explorer::Effect::List(root));
    }

    /// Whether the server's file system ignores case (Windows and macOS by default): from the
    /// host's OS in the ACP catalog, else guessed from the project's path.
    fn server_folds_case(&self, root: Option<&str>) -> bool {
        let os = self.session.composer.selector.acp_catalog.as_ref().and_then(model::new_project::picker::host_os);
        match os {
            Some(os) => matches!(os, "windows" | "macos"),
            None => root.is_some_and(|r| r.as_bytes().get(1) == Some(&b':') || r.contains('\\') || r.starts_with("/Users/")),
        }
    }

    fn decorate(&mut self) {
        let Some(root) = self.session.explorer.tree.root.clone() else {
            self.session.explorer_host.decorated = None;
            return;
        };
        let revision = self.session.git.cache.status_revision();
        if matches!(&self.session.explorer_host.decorated, Some((r, at)) if *r == root && *at == revision) {
            return;
        }
        self.session.explorer.tree.decorations = model::explorer::git::Decorations::build(&root, self.session.git.cache.statuses(&root));
        self.session.explorer_host.decorated = Some((root, revision));
    }

    fn search(&mut self, request: Request) {
        log::info!("[explorer] search {}", match &request {
            Request::Content { id, .. } => format!("content #{id}"),
            Request::FileNames { id, .. } => format!("file names #{id}"),
        });
        let Some(host) = &mut self.session.host else {
            match request {
                Request::Content { id, root, .. } => self.session.explorer.tree.search.content_done(id, &root, Err("No server".into())),
                Request::FileNames { id, root, .. } => self.session.explorer.tree.search.files_done(id, &root, Err("No server".into())),
            }
            return;
        };
        match &request {
            Request::Content { root, query, .. } => {
                let body = json!({ "scopeRoot": root, "rootPath": root, "query": query });
                let request_body = HttpRequest { method: Method::Post, path: "/search/content".into(), body: Some(body), command_id: None };
                host.request(request_body, Fetch::ExplorerSearch(request));
            }
            Request::FileNames { root, query, .. } => {
                let url = format!("/search/file-names?root={}&query={}", ui::composer::encode_query(root), ui::composer::encode_query(query));
                host.fetch(url, Fetch::ExplorerSearch(request));
            }
        }
    }

    pub(crate) fn run_explorer_effects(&mut self) {
        for effect in std::mem::take(&mut self.session.explorer.effects) {
            match effect {
                Effect::List(dir) => {
                    let url = format!("/fs/ls?path={}", ui::composer::encode_query(&dir));
                    match &mut self.session.host {
                        Some(host) => host.fetch(url, Fetch::ExplorerList(dir)),
                        None => self.explorer_listed(dir, Err("No server".into())),
                    }
                }
                Effect::Run(op) => self.run_op(op),
                Effect::Open(path) => self.open_file(&path),
                Effect::Renamed { from, to } => {
                    self.editor_images_forget(&from);
                    self.editor_images_forget(&to);
                    let owner = self.session.editor_host.renames.iter().find(|h| h.sent && h.from == from && h.to == to).map(|h| h.project.clone());
                    match owner {
                        Some(project) if project != self.session.workspace.store.active_project_id => {
                            log::info!("[explorer] a rename answered after its project was left; its parked files follow");
                            self.session.workspace.rename_parked(&project, |path| under(path, &from).map(|rest| format!("{to}{rest}")));
                            // Project roots may overlap, so a file the project on screen has open
                            // under the same folder moved too.
                            self.follow_rename(&from, &to);
                        }
                        _ => self.follow_rename(&from, &to),
                    }
                }
                Effect::Deleted { path: gone } => {
                    self.editor_images_forget(&gone);
                    // A save another project's rename holds for this path must not write it back.
                    self.drop_deleted_saves(&gone);
                    for path in self.open_editor_paths() {
                        if under(&path, &gone).is_some() {
                            self.session.workspace.close_deleted(&path);
                        }
                    }
                    self.canvas_file_changed(&gone);
                }
                Effect::Reveal(_) => {}
                Effect::Toast(message) => {
                    self.toasts.push(self.now, ToastKind::Error, message, None);
                }
                Effect::Notice(message) => {
                    self.toasts.push(self.now, ToastKind::Info, message, None);
                }
                Effect::Log { level, message } => match level {
                    Level::Error => log::error!("[explorer] {message}"),
                    Level::Warn => log::warn!("[explorer] {message}"),
                    Level::Info => log::info!("[explorer] {message}"),
                },
            }
        }
        self.run_editor_effects();
    }

    /// `renameOpenFile` for every open file at or under `from`: the buffer with its unsaved
    /// edits, its record (draft and dirty flag) and its tab move to the new path, so the tab
    /// keeps the edits instead of reading the renamed file from disk.
    fn follow_rename(&mut self, from: &str, to: &str) {
        let mut paths: BTreeSet<String> = self.open_editor_paths().into_iter().collect();
        paths.extend(self.session.editors.docs.docs.keys().cloned());
        paths.extend(self.session.workspace.files.open.iter().map(|f| f.file_path.clone()));
        for path in paths {
            let Some(rest) = under(&path, from) else { continue };
            let moved = format!("{to}{rest}");
            log::info!("[explorer] open file follows the rename: {path} -> {moved}");
            self.session.editors.rename(&path, &moved);
            self.session.workspace.files.open.retain(|f| f.file_path != moved);
            if let Some(file) = self.session.workspace.files.open.iter_mut().find(|f| f.file_path == path) {
                file.file_path.clone_from(&moved);
            }
            if self.session.editor_host.closing.remove(&path) {
                self.session.editor_host.closing.insert(moved.clone());
            }
            if self.session.editor_host.auto.writing.remove(&path) {
                self.session.editor_host.auto.writing.insert(moved.clone());
            }
            if self.session.editor_host.overwriting.remove(&path) {
                self.session.editor_host.overwriting.insert(moved.clone());
            }
            if let Some(bulk) = &mut self.session.editor_host.bulk
                && bulk.paths.remove(&path)
            {
                bulk.paths.insert(moved.clone());
            }
            self.session.workspace.step(model::workspace::Event::RenameEditorTab(path, moved));
        }
        self.session.workspace.revision += 1;
    }

    fn open_editor_paths(&self) -> Vec<String> {
        model::workspace::leaves(self.session.workspace.root())
            .into_iter()
            .flat_map(|leaf| leaf.tabs.iter())
            .filter_map(|tab| match tab {
                Tab::Editor { file_path, .. } => Some(file_path.clone()),
                _ => None,
            })
            .collect()
    }

    fn run_op(&mut self, op: Op) {
        if let Op::Rename { from, to } = &op {
            let project = self.session.workspace.store.active_project_id.clone();
            self.session.editor_host.renames.push(crate::editor_host::RenameHold::new(from, to, &project));
            self.send_renames();
            return;
        }
        self.send_op(op);
    }

    /// Sends each rename on hold once no write at or under its path is in flight.
    pub(crate) fn send_renames(&mut self) {
        let mut ready = Vec::new();
        for hold in &mut self.session.editor_host.renames {
            // `savesInFlight`: also of a file whose tab closed since.
            let writing = self.session.editors.docs.docs.values().any(|doc| doc.saving.is_some() && under(&doc.path, &hold.from).is_some())
                || self.session.editor_host.writing.keys().any(|path| under(path, &hold.from).is_some());
            if !hold.sent && !writing {
                hold.sent = true;
                ready.push(Op::Rename { from: hold.from.clone(), to: hold.to.clone() });
            }
        }
        for op in ready {
            self.send_op(op);
        }
    }

    fn send_op(&mut self, op: Op) {
        // A new file is written only where nothing is: the host refuses to replace one.
        let (path, body) = match &op {
            Op::Create { path, kind: Kind::File } => ("/fs/write", json!({ "path": path, "content": "", "expected": "absent" })),
            Op::Create { path, kind: Kind::Folder } => ("/fs/mkdir", json!({ "path": path })),
            Op::Rename { from, to } => ("/fs/rename", json!({ "from": from, "to": to })),
            // `copyPath`: a folder copies as a new empty folder.
            Op::Copy { to, dir: true, .. } => ("/fs/mkdir", json!({ "path": to })),
            Op::Copy { from, to, dir: false } => ("/fs/copy", json!({ "from": from, "to": to })),
            Op::Delete { entry } => ("/fs/delete", json!({ "path": entry.path, "recursive": entry.dir })),
        };
        log::info!("[explorer] {path} {op:?}");
        let command_id = Some(self.session.workspace.ids().next_id());
        let request = HttpRequest { method: Method::Post, path: path.into(), body: Some(body), command_id };
        match &mut self.session.host {
            Some(host) => host.request(request, Fetch::ExplorerOp(op)),
            None => {
                if let Op::Rename { from, to } = &op {
                    let (from, to) = (from.clone(), to.clone());
                    self.session.explorer.step(Event::Done { op, result: Err("No server".into()) });
                    self.rename_answered(&from, &to, false);
                } else {
                    self.session.explorer.step(Event::Done { op, result: Err("No server".into()) });
                }
            }
        }
    }

    /// A folder's listing answered. A New File or New Folder waiting on a folder that never
    /// listed gives up with a toast and no input row (`expandDirectoryChain` answers
    /// `load-failed`, and `startHeaderCreate` and `startCreateIn` toast it).
    pub(crate) fn explorer_listed(&mut self, dir: String, result: Result<Vec<Entry>, String>) {
        let waiting = result.is_err()
            && matches!(&self.session.explorer.tree.inline, Some(model::explorer::Inline::Create { parent, .. }) if *parent == dir)
            && !matches!(self.session.explorer.tree.listings.get(&dir), Some(model::explorer::Listing::Ready(_)));
        self.session.explorer.step(Event::Listed { dir: dir.clone(), result });
        if waiting {
            log::warn!("[explorer] the create target {dir} could not be opened");
            self.session.explorer.step(Event::CancelInline);
            self.toasts.push(self.now, ToastKind::Error, TARGET_FAILED, Some(TARGET_FAILED_BODY));
        }
    }

    pub(crate) fn explorer_fetched(&mut self, tag: Fetch, result: Result<Value, HttpError>) {
        match tag {
            Fetch::ExplorerList(dir) => {
                let result = result
                    .map_err(|e| e.to_string())
                    .and_then(|v| Entry::parse_listing(&v).ok_or_else(|| "the listing was not a list".to_owned()));
                self.explorer_listed(dir, result);
            }
            Fetch::ExplorerSearch(request) => {
                let error = |e: HttpError| match e {
                    HttpError::Refused { message, .. } => message,
                    other => other.to_string(),
                };
                let search = &mut self.session.explorer.tree.search;
                match request {
                    Request::Content { id, root, .. } => {
                        let result = result.map_err(error).and_then(|v| Content::parse(&v).ok_or_else(|| "the search answer was not readable".to_owned()));
                        search.content_done(id, &root, result);
                    }
                    Request::FileNames { id, root, .. } => {
                        let result = result.map_err(error).and_then(|v| parse_file_names(&root, &v).ok_or_else(|| "the search answer was not readable".to_owned()));
                        search.files_done(id, &root, result);
                    }
                }
            }
            Fetch::ExplorerOp(op) => {
                let result = result.map(|_| ()).map_err(|e| match e {
                    HttpError::Refused { message, .. } => message,
                    other => other.to_string(),
                });
                let rename = match &op {
                    Op::Rename { from, to } => Some((from.clone(), to.clone(), result.is_ok())),
                    _ => None,
                };
                self.session.explorer.step(Event::Done { op, result });
                if let Some((from, to, renamed)) = rename {
                    // The open files follow the rename before the saves it held write.
                    self.run_explorer_effects();
                    self.rename_answered(&from, &to, renamed);
                    return;
                }
            }
            _ => return,
        }
        self.run_explorer_effects();
    }

    /// Records the panes' rects for a file drag, as the workspace view does for a tab drag.
    pub(crate) fn measure_panes(&self, cx: &Cx<State>) {
        let mut g = Geometry::default();
        for leaf in model::workspace::leaves(self.session.workspace.root()) {
            if let Some(rect) = cx.layout(&format!("pane-content-{}", leaf.id)) {
                g.contents.push((leaf.id.clone(), rect));
            }
        }
        *self.session.explorer_host.geometry.borrow_mut() = g;
    }
}

/// `path` at or under `dir`: what follows `dir` in it.
pub(crate) fn under<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(dir)?;
    (rest.is_empty() || rest.starts_with(['/', '\\'])).then_some(rest)
}

/// A file row's drag: the panes' drop zones light up as a tab drag's do, and the release opens
/// the file in the pane, or in a new split at its edge.
fn file_drag(s: &mut State, drag: &FileDrag, phase: Phase, cancelled: bool) {
    let fullscreen = s.session.workspace.tree().fullscreen_pane_id.clone();
    let target = s.session.explorer_host.geometry.borrow().target(drag.point, fullscreen.as_deref());
    if phase != Phase::Up {
        s.session.workspace.drag = Some(TabDrag { tab: String::new(), source: String::new(), point: drag.point, moving: true, target });
        return;
    }
    s.session.workspace.drag = None;
    if cancelled {
        return;
    }
    let Some(DropTarget::Zone { pane, position }) = target else { return };
    let path = drag.path.clone();
    log::info!("[explorer] dropped {path} on pane {pane} ({position:?})");
    s.open_dropped_file(path, &pane, position);
}

impl State {
    /// Opens a dropped file in `pane`, or in a new split at its edge. The tab limit may close
    /// the drop pane's only file first, and its pane with it: the file then opens in the
    /// active pane instead of being lost.
    pub(crate) fn open_dropped_file(&mut self, path: String, pane: &str, position: Position) {
        if !self.admit_editor_file(&path) {
            return;
        }
        let alive = model::workspace::leaves(self.session.workspace.root()).iter().any(|leaf| leaf.id == pane);
        let pane = if alive { pane.to_owned() } else { self.session.workspace.tree().active_pane_id.clone() };
        open_in_pane(self, path, pane, position);
    }
}

fn open_in_pane(s: &mut State, path: String, pane: String, position: Position) {
    if position == Position::Center {
        s.session.workspace.step(model::workspace::Event::AddEditorTab(path, Some(pane)));
    } else {
        let direction = if matches!(position, Position::Left | Position::Right) { Direction::Horizontal } else { Direction::Vertical };
        let tab = Tab::Editor { id: model::workspace::editor_tab_id(&path), file_path: path };
        s.session.workspace.step(model::workspace::Event::SplitPane(pane, direction, tab, Some(position), None));
    }
    s.sync_editors();
}

fn open_terminal(s: &mut State, dir: &str) {
    s.spawn_terminal_in(None, Some(dir.to_owned()));
}
