//! The editor's effects on the host: an editor tab on screen opens its file (`GET /fs/read`), a
//! save writes it (`POST /fs/write` with the hash it was read at), and the unsaved-changes
//! dialog's Save writes before the tab closes. Drafts follow into the workspace record, which
//! the app already persists, so an unsaved buffer comes back after a reload.

use std::collections::BTreeSet;

use client::http::{HttpError, HttpRequest, Method};
use model::Level;
use model::editor::{Draft, Effect, Event, Load, Read};
use model::persistence::{Cursor, OpenFile, ViewMode};
use model::workspace::Tab;
use serde_json::{Value, json};
use ui::overlay::ToastKind;

use crate::State;
use crate::host::Fetch;

/// How long the buffer rests before its draft is copied into the record, as `CodeEditor`'s
/// 300 ms change debounce.
const DRAFT_DEBOUNCE: f64 = 0.3;

/// The unsaved-changes dialog's Save failed (`use-editor-tab-close.ts`).
pub(crate) const DIALOG_SAVE_FAILED: &str = "Failed to save file. Changes were not discarded.";
/// Bulk close's Save & Close failed (`use-bulk-tab-close.ts`).
pub(crate) const BULK_SAVE_FAILED: &str = "Failed to save file. No tabs were closed.";

/// One bulk close's saves on the wire. The token is the workspace dialog's token: a late
/// completion from a project the user already left must not resolve the next project's dialog.
pub(crate) struct BulkSave {
    pub(crate) token: u64,
    pub(crate) paths: BTreeSet<String>,
}

#[derive(Default)]
pub struct EditorHost {
    /// Files whose tab closes once their save lands (the unsaved-changes dialog's Save).
    pub(crate) closing: BTreeSet<String>,
    /// Dirty files a bulk close still waits on before any of its tabs close.
    pub(crate) bulk: Option<BulkSave>,
    /// Each file's buffer revision, when it last changed, and whether its draft was copied
    /// since.
    drafted: std::collections::BTreeMap<String, (u64, f64, bool)>,
    pub(crate) auto: crate::editor_autosave::AutoSave,
    /// Explorer renames on hold or on the wire (`renamesInFlight`).
    pub(crate) renames: Vec<RenameHold>,
    /// Files whose write in flight is the "File changed externally" toast's Overwrite, which
    /// toasts nothing (`overwriteFile` has no toast of its own).
    pub(crate) overwriting: BTreeSet<String>,
    /// A failed bulk close's other saves still on the wire: React saves one at a time and
    /// stops at the first failure, so their answers toast nothing.
    pub(crate) quiet: BTreeSet<String>,
    /// The writes on the wire, by path: a file closed meanwhile has none in its `Doc`.
    pub(crate) writing: std::collections::BTreeMap<String, usize>,
    /// Every write sent: its path, text and precondition.
    #[cfg(test)]
    pub(crate) writes: Vec<(String, String, Option<String>)>,
    /// Every file read sent.
    #[cfg(test)]
    pub(crate) reads: Vec<String>,
}

/// An explorer rename of `from`, which moves the files at or under it: it is sent once no
/// write there is in flight, so a write already sent lands before the move, and a write asked
/// for meanwhile waits for its answer, then goes wherever the file ended up
/// (`renameBetweenSaves`).
pub(crate) struct RenameHold {
    pub(crate) from: String,
    pub(crate) to: String,
    /// The project the rename was asked in: its open files follow the rename.
    pub(crate) project: String,
    pub(crate) sent: bool,
    /// The files whose write waits, by the project that asked for it and the file's path
    /// before the rename. Only a close in that project drops it, and two projects with the
    /// same file open each keep their own.
    held: std::collections::BTreeMap<(String, String), Held>,
}

/// A write waiting for a rename. An Overwrite or a user save stays one when a later save of
/// the same file is held too.
#[derive(Default)]
struct Held {
    overwrite: bool,
    asked: bool,
    /// The last held write, sent as is when the file's tab closed meanwhile.
    content: String,
    expected: Option<String>,
}

impl RenameHold {
    pub(crate) fn new(from: &str, to: &str, project: &str) -> Self {
        Self { from: from.to_owned(), to: to.to_owned(), project: project.to_owned(), sent: false, held: std::collections::BTreeMap::new() }
    }
}

impl EditorHost {
    /// The open files of `project` whose save a rename holds.
    /// How many saves wait for a rename, in any project.
    pub(crate) fn held_saves(&self) -> usize {
        self.renames.iter().map(|hold| hold.held.len()).sum()
    }

    pub(crate) fn held_in(&self, project: &str) -> BTreeSet<String> {
        self.renames.iter().flat_map(|hold| hold.held.keys()).filter(|(p, _)| p == project).map(|(_, path)| path.clone()).collect()
    }
}

impl State {
    /// Opens `path` in the active pane (the explorer, a file link). `.figcraft` documents open
    /// in the project's singleton canvas tab instead of the text editor.
    pub fn open_file(&mut self, path: &str) {
        self.try_open_file(path);
    }

    /// [`State::open_file`]; false when the file was turned down.
    fn try_open_file(&mut self, path: &str) -> bool {
        if ui::canvas::is_canvas_doc_path(path) {
            self.open_canvas_for_active(path);
            return true;
        }
        if !self.admit_editor_file(path) {
            return false;
        }
        self.show_workspace();
        self.leave_quick_view("open-file");
        self.session.workspace.step(model::workspace::Event::AddEditorTab(path.to_owned(), None));
        self.sync_editors();
        true
    }

    /// Opens `path` with the caret on `line`; a Markdown or SVG file opens as source so the line shows.
    pub(crate) fn open_file_at(&mut self, path: &str, line: usize) {
        if !self.try_open_file(path) {
            return;
        }
        if ui::editor::is_markdown(path) || ui::editor::is_svg(path) {
            self.session.editors.set_preview(path, false);
            if let Some(file) = self.session.workspace.files.open.iter_mut().find(|f| f.file_path == path) {
                file.view_mode = ViewMode::Code;
            }
        }
        // Only a file that opens as text takes the caret (an image or a canvas has no doc).
        if ui::viewers::viewer_for_path(path).is_none() && !ui::canvas::is_canvas_doc_path(path) {
            self.session.editors.reveal_line(path, line);
        }
    }

    /// Opens `path` with the caret on `line`; a Markdown or SVG file opens as source so the line shows.
    pub(crate) fn open_file_at(&mut self, path: &str, line: usize) {
        self.open_file(path);
        if ui::editor::is_markdown(path) || ui::editor::is_svg(path) {
            self.session.editors.set_preview(path, false);
            if let Some(file) = self.session.workspace.files.open.iter_mut().find(|f| f.file_path == path) {
                file.view_mode = ViewMode::Code;
            }
        }
        // Only a file that opens as text takes the caret (an image or a canvas has no doc).
        if ui::viewers::viewer_for_path(path).is_none() && !ui::canvas::is_canvas_doc_path(path) {
            self.session.editors.reveal_line(path, line);
        }
    }

    /// Mounts a file for every editor tab of the visible project and drops files whose tab
    /// closed; then runs what the files asked.
    pub(crate) fn sync_editors(&mut self) {
        self.drop_closed_saves();
        self.refresh_save_shortcut();
        let mut shown = BTreeSet::new();
        for leaf in model::workspace::leaves(self.session.workspace.root()) {
            for tab in &leaf.tabs {
                if let Tab::Editor { file_path, .. } = tab {
                    shown.insert(file_path.clone());
                }
            }
        }
        // A line waiting for a file with no text tab (closed, or shown by a viewer) waits no more.
        let orphaned: Vec<String> = self
            .session.editors
            .lines
            .keys()
            .filter(|p| ui::viewers::viewer_for_path(p).is_some() || (!shown.contains(*p) && !self.session.editors.docs.docs.contains_key(*p)))
            .cloned()
            .collect();
        for path in orphaned {
            self.session.editors.lines.remove(&path);
        }
        if !self.session.workspace.ready {
            return;
        }
        for path in &shown {
            if let Some(kind) = ui::viewers::viewer_for_path(path) {
                self.session.viewers.open(path, kind);
                // `persistedFile` keeps an image, PDF or video as a plain entry, so its tab
                // comes back on reload.
                if self.session.workspace.files.get(path).is_none() {
                    self.session.workspace.files.open.push(plain_file(path, ViewMode::Code));
                    self.session.workspace.revision += 1;
                }
                continue;
            }
            if self.session.editors.docs.docs.contains_key(path) {
                continue;
            }
            let draft = self.session.workspace.files.get(path).and_then(|f| {
                f.draft_content
                    .clone()
                    .filter(|_| f.is_dirty)
                    .map(|content| Draft { content, saved_at: f.last_modified })
            });
            if self.session.workspace.files.get(path).is_none() {
                let mode = if ui::editor::is_markdown(path) || ui::editor::is_svg(path) { ViewMode::Preview } else { ViewMode::Code };
                self.session.workspace.files.open.push(plain_file(path, mode));
            }
            self.session.editors.open(path, draft);
            let preview = self.session.workspace.files.get(path).is_some_and(|f| f.view_mode != ViewMode::Code);
            self.session.editors.set_preview(path, preview);
        }
        self.session.editors.follow_find();
        let gone: Vec<String> = self.session.editors.docs.docs.keys().filter(|p| !shown.contains(*p)).cloned().collect();
        for path in gone {
            self.session.editors.close(&path);
            self.session.editor_host.drafted.remove(&path);
            self.session.editor_host.overwriting.remove(&path);
        }
        let gone: Vec<String> = self.session.viewers.files.keys().filter(|p| !shown.contains(*p)).cloned().collect();
        for path in gone {
            self.session.viewers.close(&path);
        }
        self.run_editor_effects();
        self.run_viewer_effects();
    }

    pub(crate) fn run_editor_effects(&mut self) {
        // A save the user asked for owns its toast, over an auto save's or Overwrite's silence.
        for path in std::mem::take(&mut self.session.editors.asked) {
            self.session.editor_host.auto.writing.remove(&path);
            self.session.editor_host.overwriting.remove(&path);
        }
        // An effect may ask for more (a tab waiting to close saves again).
        while !self.session.editors.effects.is_empty() {
            self.run_editor_effects_once();
        }
        self.send_renames();
    }

    /// The rename of `from` to `to` answered: the saves it held write now, at the new path
    /// when it moved the file.
    pub(crate) fn rename_answered(&mut self, from: &str, to: &str, renamed: bool) {
        self.drop_closed_saves();
        let Some(at) = self.session.editor_host.renames.iter().position(|h| h.sent && h.from == from && h.to == to) else {
            return;
        };
        let hold = self.session.editor_host.renames.remove(at);
        let visible = self.session.workspace.store.active_project_id.clone();
        // Whoever asked for a save and speaks for it still does (`quiet`), under the new path.
        let mut quiet = Vec::new();
        for ((project, before), held) in hold.held {
            let path = match crate::explorer_host::under(&before, from) {
                Some(rest) if renamed => format!("{to}{rest}"),
                _ => before.clone(),
            };
            if self.session.editor_host.quiet.remove(&before) {
                self.quit_quiet_moved(&before, &path);
                quiet.push(path.clone());
            }
            if project != visible || !self.session.editors.docs.docs.contains_key(&path) {
                // Its project was left: the write goes as one already sent would have, even
                // when the project on screen has the same file open.
                self.write_file(project, path, held.content, held.expected, held.asked);
                continue;
            }
            if held.asked {
                self.session.editor_host.auto.writing.remove(&path);
            }
            let event = if held.overwrite { Event::Overwrite { path } } else { Event::Save { path } };
            self.session.editors.step(event);
        }
        self.run_editor_effects();
        self.session.editor_host.quiet.extend(quiet);
    }

    /// A file closed in a project drops the saves a rename holds for it in that project: its
    /// unsaved text was discarded, as React's save finds no open file (`if (!file) return
    /// false`). A project left parks its files rather than closing them, so their held saves
    /// still write, even when another project closes the same path.
    fn drop_closed_saves(&mut self) {
        for closed in std::mem::take(&mut self.session.workspace.closed_files) {
            let key = (closed.project, closed.path);
            for hold in &mut self.session.editor_host.renames {
                if hold.held.remove(&key).is_some() {
                    log::info!("[editor] a save held by a rename was dropped: its file was closed");
                }
            }
        }
    }

    /// A path deleted on disk drops the saves a rename holds for it in every project: their
    /// unsaved text went with the file, and writing it would bring the file back. The delete
    /// may name the path before the rename (a held save keeps its old path) or after it.
    pub(crate) fn drop_deleted_saves(&mut self, gone: &str) {
        let mut dropped = 0;
        for hold in &mut self.session.editor_host.renames {
            let (from, to) = (hold.from.clone(), hold.to.clone());
            let before = hold.held.len();
            hold.held.retain(|(_, path), _| {
                let moved = crate::explorer_host::under(path, &from).map(|rest| format!("{to}{rest}"));
                crate::explorer_host::under(path, gone).is_none()
                    && !moved.is_some_and(|moved| crate::explorer_host::under(&moved, gone).is_some())
            });
            dropped += before - hold.held.len();
        }
        if dropped > 0 {
            log::info!("[editor] dropped {dropped} saves a rename held for a deleted file");
        }
    }

    fn run_editor_effects_once(&mut self) {
        for effect in std::mem::take(&mut self.session.editors.effects) {
            match effect {
                Effect::Read { path } => {
                    #[cfg(test)]
                    self.session.editor_host.reads.push(path.clone());
                    let url = format!("/fs/read?path={}", ui::composer::encode_query(&path));
                    match &mut self.session.host {
                        Some(host) => host.fetch(url, Fetch::FileRead(path)),
                        None => self.session.editors.step(Event::Loaded { path, result: Err(("NO_SERVER".into(), "No server".into())) }),
                    }
                }
                Effect::Write { path, content, expected } => {
                    let asked = !self.session.editor_host.auto.writing.contains(&path);
                    let project = self.session.workspace.store.active_project_id.clone();
                    self.write_file(project, path, content, expected, asked);
                }
                Effect::ReadBack { path, content } => {
                    let url = format!("/fs/read?path={}", ui::composer::encode_query(&path));
                    match &mut self.session.host {
                        Some(host) => host.fetch(url, Fetch::FileReadBack { path, content }),
                        None => self.session.editors.step(Event::ReadBack { path, content, disk: None }),
                    }
                }
                Effect::Saved { path, clean, wrote } => {
                    if wrote {
                        self.renew_self_save(&path);
                    }
                    self.editor_images_forget(&path);
                    let auto = self.auto_save_landed(&path);
                    let overwrite = self.session.editor_host.overwriting.remove(&path);
                    let quiet = self.session.editor_host.quiet.remove(&path);
                    // The unsaved-changes dialog and bulk close save without a toast of their own.
                    let closing = self.session.editor_host.closing.contains(&path)
                        || self.session.editor_host.bulk.as_ref().is_some_and(|bulk| bulk.paths.contains(&path));
                    if !auto && !overwrite && !closing && !quiet {
                        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_owned();
                        self.toasts.push(self.now, ToastKind::Success, format!("{name} saved"), None);
                    }
                    if !clean {
                        // Edits landed while the write was in flight: a close waiting on the
                        // write saves again, and closes only once the disk holds them.
                        let waiting = self.session.editor_host.bulk.as_ref().is_some_and(|bulk| bulk.paths.contains(&path));
                        if self.session.editor_host.closing.contains(&path) || waiting {
                            self.session.editors.save(&path);
                        }
                        continue;
                    }
                    if let Some(file) = self.session.workspace.files.open.iter_mut().find(|f| f.file_path == path) {
                        file.is_dirty = false;
                        file.draft_content = None;
                        self.session.workspace.revision += 1;
                    }
                    if self.session.editor_host.closing.remove(&path) {
                        self.session.workspace.saved(&path);
                    }
                    let waiting = self.session.editor_host.bulk.as_ref().is_some_and(|bulk| bulk.paths.contains(&path));
                    if waiting {
                        let done = self.session.editor_host.bulk.as_mut().and_then(|bulk| {
                            bulk.paths.remove(&path);
                            bulk.paths.is_empty().then_some(bulk.token)
                        });
                        if let Some(token) = done {
                            self.session.editor_host.bulk = None;
                            self.session.workspace.bulk_close_saved(token);
                        }
                    }
                }
                Effect::SaveFailed { path, .. } => {
                    let auto = self.auto_save_failed(&path);
                    let overwrite = self.session.editor_host.overwriting.remove(&path);
                    let closing = self.session.editor_host.closing.remove(&path);
                    self.session.workspace.save_failed(&path);
                    let quiet = self.session.editor_host.quiet.contains(&path);
                    let bulk = match self.session.editor_host.bulk.take_if(|bulk| bulk.paths.contains(&path)) {
                        Some(bulk) => {
                            self.session.workspace.bulk_close_failed(bulk.token);
                            // The bulk's other saves are already on the wire; React stops at the
                            // first failure, so their answers stay silent. The failing path is
                            // not one of them: its own conflict toast still asks the user.
                            let mut rest = bulk.paths;
                            rest.remove(&path);
                            self.session.editor_host.quiet.extend(rest);
                            true
                        }
                        None => false,
                    };
                    let message = if auto || overwrite || quiet {
                        None
                    } else if closing {
                        Some(DIALOG_SAVE_FAILED.to_owned())
                    } else if bulk {
                        Some(BULK_SAVE_FAILED.to_owned())
                    } else {
                        Some(format!("Failed to save {}", path.rsplit(['/', '\\']).next().unwrap_or(&path)))
                    };
                    if let Some(message) = message {
                        self.toast_error(&message, "");
                    }
                }
                Effect::ReloadFailed { path, message } => {
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_owned();
                    self.toast_error(&format!("Could not reload {name}"), &message);
                }
                Effect::ExternalChange { path } => {
                    self.editor_images_forget(&path);
                    self.session.editor_host.closing.remove(&path);
                    self.session.workspace.save_failed(&path);
                    // The bulk's other saves stay silent (React stops at the first failure), but
                    // the changed file itself always offers Overwrite and Reload.
                    self.session.editor_host.quiet.remove(&path);
                    self.toast_save_conflict(&path);
                    if self.session.editor_host.bulk.as_ref().is_some_and(|bulk| bulk.paths.contains(&path))
                        && let Some(bulk) = self.session.editor_host.bulk.take()
                    {
                        self.session.workspace.bulk_close_failed(bulk.token);
                    }
                }
                Effect::Log { level, message } => match level {
                    Level::Error => log::error!("[editor] {message}"),
                    Level::Warn => log::warn!("[editor] {message}"),
                    Level::Info => log::info!("[editor] {message}"),
                },
            }
        }
    }

    /// Sends a write `project` asked for, or holds it while a rename moves its file. `asked`:
    /// the user asked for it, so it toasts.
    fn write_file(&mut self, project: String, path: String, content: String, expected: Option<String>, asked: bool) {
        // A save the user or the app asks for now speaks for itself.
        self.session.editor_host.quiet.remove(&path);
        if let Some(hold) = self.session.editor_host.renames.iter_mut().find(|h| crate::explorer_host::under(&path, &h.from).is_some()) {
            log::info!("[editor] the save of {path} waits for the rename of {}", hold.from);
            if let Some(doc) = self.session.editors.docs.docs.get_mut(&path)
                && project == self.session.workspace.store.active_project_id
            {
                doc.saving = None;
            }
            let held = hold.held.entry((project, path)).or_default();
            held.overwrite |= expected.is_none();
            held.asked |= asked;
            held.content = content;
            held.expected = if held.overwrite { None } else { expected };
            return;
        }
        #[cfg(test)]
        self.session.editor_host.writes.push((path.clone(), content.clone(), expected.clone()));
        self.note_self_save(&path);
        let mut body = json!({ "path": path, "content": content });
        if let Some(hash) = expected {
            body["expected"] = json!({ "sha256": hash });
        }
        let command_id = Some(self.session.workspace.ids().next_id());
        let request = HttpRequest { method: Method::Post, path: "/fs/write".into(), body: Some(body), command_id };
        if let Some(host) = &mut self.session.host {
            *self.session.editor_host.writing.entry(path.clone()).or_default() += 1;
            host.request(request, Fetch::FileWrite { path, content });
        }
    }

    /// A new link took over, and what the old one still had to answer for files never comes.
    /// A save may have landed or not (`NETWORK_ERROR`: the model reads the file back), a rename
    /// counts as failed, and a file that was being read is read again.
    pub(crate) fn file_calls_link_replaced(&mut self) {
        self.session.editor_host.writing.clear();
        let docs = self.session.editors.docs.docs.values();
        let (mut saving, mut reading) = (Vec::new(), Vec::new());
        for doc in docs {
            if let Some(content) = &doc.saving {
                saving.push((doc.path.clone(), content.clone()));
            }
            if doc.load == Load::Loading {
                reading.push(doc.path.clone());
            }
        }
        let mut renames = Vec::new();
        let visible = &self.session.workspace.store.active_project_id;
        let mut refused = Vec::new();
        for hold in self.session.editor_host.renames.iter_mut().filter(|hold| hold.sent) {
            // The rename may have gone through. An Overwrite would then bring the old file back;
            // a plain save is refused there, and the user is asked again. A project that was left
            // can't ask: the text stays with its workspace, unsaved.
            hold.held.retain(|(project, path), held| {
                let sent_as_is = project != visible || !self.session.editors.docs.docs.contains_key(path);
                let refuse = sent_as_is && held.expected.is_none();
                if refuse {
                    refused.push(path.clone());
                }
                !refuse
            });
            for held in hold.held.values_mut() {
                held.overwrite = false;
            }
            for doc in self.session.editors.docs.docs.values_mut().filter(|doc| crate::explorer_host::under(&doc.path, &hold.from).is_some()) {
                doc.check_again();
            }
            renames.push((hold.from.clone(), hold.to.clone()));
        }
        if saving.len() + reading.len() + renames.len() > 0 {
            log::warn!("[editor] a new link: {} saves, {} reads and {} renames had no answer yet", saving.len(), reading.len(), renames.len());
        }
        for path in refused {
            log::warn!("[editor] an overwrite held by a rename was not sent: the rename may have gone through");
            self.toast_error(&format!("Failed to save {}", path.rsplit(['/', '\\']).next().unwrap_or(&path)), "");
        }
        let lost = || HttpError::Network("the connection was replaced".to_owned());
        for (path, content) in saving {
            self.editor_fetched(Fetch::FileWrite { path, content }, Err(lost()));
        }
        for path in reading {
            self.session.editors.effects.push(Effect::Read { path });
        }
        for (from, to) in renames {
            self.explorer_fetched(Fetch::ExplorerOp(model::explorer::Op::Rename { from, to }), Err(lost()));
        }
        self.run_editor_effects();
    }

    /// Whether a rename in progress holds a save of the project on screen until it is answered.
    pub(crate) fn rename_holds_a_save(&self) -> bool {
        let active = &self.session.workspace.store.active_project_id;
        self.session.editor_host.renames.iter().any(|hold| hold.held.keys().any(|(project, _)| project == active))
    }

    /// An answer to a read or write the editor asked for.
    pub(crate) fn editor_fetched(&mut self, tag: Fetch, result: Result<Value, HttpError>) {
        match tag {
            Fetch::FileRead(path) => {
                self.session.editors.step(Event::Loaded { path, result: read_body(result) });
            }
            Fetch::FileRefresh(path) => {
                self.session.editors.step(Event::Refreshed { path, result: read_body(result) });
            }
            Fetch::FileWrite { path, content } => {
                if let Some(count) = self.session.editor_host.writing.get_mut(&path) {
                    *count -= 1;
                    if *count == 0 {
                        self.session.editor_host.writing.remove(&path);
                    }
                }
                let result = result.map(|_| ()).map_err(refusal);
                self.session.editors.step(Event::Written { path, content, result });
            }
            Fetch::FileReadBack { path, content } => {
                let disk = result.ok().and_then(|v| v.get("content").and_then(Value::as_str).map(str::to_owned));
                self.session.editors.step(Event::ReadBack { path, content, disk });
            }
            _ => {}
        }
        self.run_editor_effects();
    }

    /// The bulk-close dialog's Save & Close: every currently dirty editor among `tabs` must
    /// save before any tab closes. One refusal or draft conflict aborts the whole close.
    pub(crate) fn save_and_close_bulk(&mut self, token: u64, tabs: Vec<Tab>) {
        self.sync_editors();
        let mut dirty = Vec::new();
        for tab in &tabs {
            let Tab::Editor { file_path, .. } = tab else { continue };
            let Some(doc) = self.session.editors.docs.docs.get(file_path) else { continue };
            if doc.draft_conflict.is_some() {
                log::warn!("[editor] bulk close aborted: an editor has an unresolved draft conflict");
                self.toast_error("Bulk close aborted", "Resolve the draft conflict first");
                self.session.workspace.bulk_close_failed(token);
                return;
            }
            if doc.needs_attention() {
                if doc.load != Load::Ready {
                    log::warn!("[editor] bulk close aborted: an editor is not ready to save");
                    self.toast_error("Bulk close aborted", "A file is not ready to save");
                    self.session.workspace.bulk_close_failed(token);
                    return;
                }
                dirty.push(file_path.clone());
            }
        }
        if dirty.is_empty() {
            self.session.workspace.bulk_close_saved(token);
            return;
        }
        self.session.editor_host.bulk = Some(BulkSave { token, paths: dirty.iter().cloned().collect() });
        for path in dirty {
            self.session.editors.save(&path);
        }
        self.run_editor_effects();
    }

    /// The unsaved-changes dialog's Save: write the buffer with the hash it was read at, and
    /// close the tab once the disk holds every edit (a write in flight lands first, then the
    /// newer text is written). A tab whose file never mounted mounts it first, so its draft is
    /// written with the same check; with no draft there is nothing to write.
    pub(crate) fn save_and_close(&mut self, path: String) {
        self.session.editor_host.closing.insert(path.clone());
        if !self.session.editors.docs.docs.contains_key(&path) {
            self.sync_editors();
        }
        let conflict = self.session.editors.docs.docs.get(&path).is_some_and(|doc| doc.draft_conflict.is_some());
        if conflict {
            log::warn!("[editor] save and close: the file has an unresolved draft conflict");
            self.session.editor_host.closing.remove(&path);
            self.session.workspace.save_blocked(&path);
            self.toasts.push(self.now, ToastKind::Warning, "Resolve the draft conflict first".to_owned(), None);
        } else if self.session.editors.docs.docs.contains_key(&path) {
            self.session.editors.save(&path);
        } else if self.session.workspace.files.get(&path).is_none_or(|f| !f.is_dirty || f.draft_content.is_none()) {
            self.session.editor_host.closing.remove(&path);
            self.session.workspace.saved(&path);
        } else {
            self.session.editor_host.closing.remove(&path);
            self.session.workspace.save_failed(&path);
            log::warn!("[editor] save and close: a draft has no open file to save it with");
            self.toast_error(DIALOG_SAVE_FAILED, "");
        }
        self.run_editor_effects();
    }

    /// Copies every file's draft into the workspace record now, without the debounce: before
    /// the record is saved and its project is left.
    pub(crate) fn flush_drafts(&mut self) {
        self.copy_drafts(self.now, true);
    }

    /// Copies each file's dirty state now, and its draft once the buffer rests, into the
    /// workspace record.
    pub(crate) fn sync_drafts(&mut self, now: f64) {
        self.copy_drafts(now, false);
    }

    /// Copies drafts that rested [`DRAFT_DEBOUNCE`], or every one when `forced`.
    fn copy_drafts(&mut self, now: f64, forced: bool) {
        let mut changed = false;
        for (path, doc) in &self.session.editors.docs.docs {
            let revision = doc.editor.revision();
            let entry = self.session.editor_host.drafted.entry(path.clone()).or_insert((revision, now, true));
            if entry.0 != revision {
                *entry = (revision, now, false);
            }
            let Some(file) = self.session.workspace.files.open.iter_mut().find(|f| &f.file_path == path) else {
                continue;
            };
            let preview = self.session.editors.previewing(path);
            if (ui::editor::is_markdown(path) || ui::editor::is_svg(path)) && (file.view_mode != ViewMode::Code) != preview {
                file.view_mode = if preview { ViewMode::Preview } else { ViewMode::Code };
                changed = true;
            }
            let attention = doc.needs_attention();
            let (line, col) = doc.editor.line_col();
            let cursor = Cursor { line: line as u32, col: col as u32 };
            if file.is_dirty != attention || file.cursor_position != cursor {
                file.is_dirty = attention;
                file.cursor_position = cursor;
                changed = true;
            }
            if !attention && file.draft_content.is_some() {
                file.draft_content = None;
                changed = true;
            }
            if attention && (forced || (!entry.2 && now - entry.1 >= DRAFT_DEBOUNCE)) {
                entry.2 = true;
                let draft = doc.draft();
                let content = draft.as_ref().map(|d| d.content.clone());
                if file.draft_content != content {
                    file.draft_content = content;
                    file.last_modified = draft.map_or(doc.modified_at, |d| d.saved_at);
                    changed = true;
                }
            }
        }
        if changed {
            self.session.workspace.revision += 1;
        }
    }

    /// When the next draft copy is due.
    pub(crate) fn next_draft_sync(&self) -> Option<f64> {
        self.session.editors
            .docs
            .docs
            .keys()
            .filter_map(|path| self.session.editor_host.drafted.get(path))
            .filter(|(_, _, copied)| !copied)
            .map(|(_, at, _)| at + DRAFT_DEBOUNCE)
            .reduce(f64::min)
    }
}

/// A file's first record entry: top of the file, nothing unsaved.
fn plain_file(path: &str, view_mode: ViewMode) -> OpenFile {
    OpenFile {
        file_path: path.to_owned(),
        cursor_position: Cursor { line: 1, col: 1 },
        scroll_top: 0.0,
        view_mode,
        is_dirty: false,
        draft_content: None,
        last_modified: 0.0,
    }
}

fn read_body(result: Result<Value, HttpError>) -> Result<Read, (String, String)> {
    result.map_err(refusal).and_then(|v| {
        let content = v
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| ("UNREADABLE".to_owned(), "the read had no text content".to_owned()))?;
        Ok(Read {
            content: content.to_owned(),
            modified_at: v.get("modifiedAt").and_then(Value::as_f64).unwrap_or(0.0),
            content_hash: v.get("contentHash").and_then(Value::as_str).map(str::to_owned),
        })
    })
}

/// An HTTP failure as the host's code and message.
fn refusal(e: HttpError) -> (String, String) {
    match e {
        HttpError::Refused { code, message, .. } => (code, message),
        HttpError::Network(m) => ("NETWORK_ERROR".to_owned(), m),
        HttpError::InProgress => ("COMMAND_IN_PROGRESS".to_owned(), String::new()),
    }
}

/// The app's input method handler: compositions go to the focused command editor, else to the
/// focused file editor.
pub(crate) fn on_ime(s: &mut State, ime: &rune::Ime, tx: &mut rune::Tx) -> bool {
    if let Some(id) = tx.focused().and_then(crate::command_editor::field_terminal) {
        let id = id.to_owned();
        return s.command_editor_ime(&id, ime);
    }
    if s.canvas_ime(ime, tx) {
        return true;
    }
    if s.browser_ime(ime, tx) {
        return true;
    }
    s.session.editors.takes_ime(tx.focused()) && s.session.editors.ime(ime)
}

/// Milliseconds since the epoch: the clock file times and drafts are compared on.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn epoch_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn epoch_ms() -> f64 {
    js_sys::Date::now()
}
