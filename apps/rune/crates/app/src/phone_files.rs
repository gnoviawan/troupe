//! The phone's Files sheet (`MobileFileExplorer`) over the explorer state, and its row actions
//! sheet: Rename, Duplicate and Delete, the delete asking first.

use std::collections::BTreeMap;

use model::explorer::in_spelling_of;
use rune::El;
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::explorer::{FILES, PHONE_NAME_KEY, PhoneHooks};
use ui::mobile;

use crate::explorer_host::{get, lens};
use crate::sync::Pending;
use crate::State;

/// A Files row's ⋯ sheet.
pub const FILE_ACTIONS: &str = "phone-file-actions";

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// The folder the Files sheet showed last, kept per project (`mobileFileExplorerFolder`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderMemory {
    project: String,
    /// The read is out.
    asked: bool,
    /// The number of the newest read, over all projects: only its answer counts.
    reads: u64,
    /// The stored folder is known: until then nothing is written over it.
    read: bool,
    /// What the store holds, as far as this client knows.
    saved: Option<String>,
    /// The folder on its way to the store.
    writing: Option<String>,
    /// When a write that failed goes again.
    retry_at: f64,
    /// The folder on show wasn't stored when its project was left: the store holds an older one.
    unstored: bool,
    /// Folders of other projects that weren't stored before the user went on.
    left: BTreeMap<String, String>,
}

/// How long a failed write waits.
const RETRY_AFTER: f64 = 30.0;

fn folder_key(project: &str) -> String {
    format!("mobile-file-explorer/{project}")
}

impl State {
    /// The first time the sheet opens in a project, the folder it showed last is read. A read
    /// that failed is made again the next time.
    fn remember_phone_folder(&mut self) {
        let Some(project) = self.active_project().map(|p| p.id.clone()) else { return };
        if self.phone.folder.project != project {
            let before = std::mem::take(&mut self.phone.folder);
            let mut left = before.left;
            let moved = self.session.explorer.phone_dir.take().filter(|dir| before.unstored || (before.read && before.saved.as_ref() != Some(dir)));
            if let Some(dir) = moved {
                left.insert(before.project, dir);
            }
            self.session.explorer.phone_dir = left.remove(&project);
            let unstored = self.session.explorer.phone_dir.is_some();
            self.phone.folder = FolderMemory { project: project.clone(), unstored, reads: before.reads, left, ..FolderMemory::default() };
        }
        if self.phone.folder.asked || self.phone.folder.read {
            return;
        }
        self.phone.folder.asked = true;
        self.phone.folder.reads += 1;
        let read = self.phone.folder.reads;
        let key = self.device_key(&folder_key(&project));
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::PhoneFolder(project, read));
    }

    /// The stored folder came: the sheet goes there, now or when it opens next, unless the user
    /// moved on or it lies outside the project now.
    pub(crate) fn phone_folder_read(&mut self, project: &str, read: u64, result: Result<Option<Value>, WsError>) {
        // Left and opened again, a project's folder is read once more: an older read is over.
        if self.phone.folder.project != project || self.phone.folder.reads != read {
            return;
        }
        self.phone.folder.asked = false;
        let stored = match result {
            Ok(reply) => crate::sync::stored_value(reply).and_then(|v| v.as_str().map(str::to_owned)),
            Err(e) => return log::warn!("[files] the last folder could not be read: {}", e.code),
        };
        self.phone.folder.read = true;
        let unstored = std::mem::take(&mut self.phone.folder.unstored);
        let (Some(stored), Some(root)) = (stored, self.project_by_id(project).and_then(|p| p.path.clone())) else { return };
        let Some(folder) = in_spelling_of(&root, &stored, self.server_folds_case(Some(&root))) else {
            return log::warn!("[files] the last folder is outside the project; showing the project's");
        };
        self.phone.folder.saved = Some(folder.clone());
        if unstored || self.session.explorer.phone_dir.as_ref().is_some_and(|dir| *dir != root) {
            return;
        }
        if self.overlays.is_open(FILES) {
            self.session.explorer.browse(folder);
            self.run_explorer_effects();
        } else {
            self.session.explorer.phone_dir = Some(folder);
        }
    }

    /// A move in the sheet is stored.
    pub(crate) fn phone_folder_tick(&mut self) {
        let memory = &self.phone.folder;
        if !memory.read || memory.writing.is_some() || self.now < memory.retry_at {
            return;
        }
        // By the project's own folder: the tree can still be another project's.
        let Some(root) = self.active_project().filter(|p| p.id == memory.project).and_then(|p| p.path.clone()) else { return };
        let Some(shown) = self.session.explorer.phone_dir.clone().filter(|dir| model::explorer::is_within(dir, &root)) else { return };
        if shown == *memory.saved.as_ref().unwrap_or(&root) {
            return;
        }
        let project = memory.project.clone();
        self.phone.folder.writing = Some(shown.clone());
        self.write(&folder_key(&project), Value::from(shown), Pending::PhoneFolderWritten(project));
    }

    pub(crate) fn phone_folder_written(&mut self, project: &str, result: Result<Option<Value>, WsError>) {
        if self.phone.folder.project != project {
            return;
        }
        let written = self.phone.folder.writing.take();
        match result {
            Ok(_) => self.phone.folder.saved = written,
            Err(e) => {
                log::warn!("[files] the folder could not be stored: {}; trying again later", e.code);
                self.phone.folder.retry_at = self.now + RETRY_AFTER;
            }
        }
    }

    /// The More sheet's Files row and the drawer's Files view.
    pub(crate) fn open_files(&mut self) {
        self.remember_phone_folder();
        self.session.explorer.open_phone();
        self.overlays.open(FILES);
        self.run_explorer_effects();
    }
}

fn hooks() -> PhoneHooks<State> {
    PhoneHooks {
        close: |s: &mut State| s.close(FILES),
        actions: |s: &mut State, path: &str| {
            s.phone.file = Some(path.to_owned());
            s.overlays.open(FILE_ACTIONS);
        },
        open_file: |s: &mut State, path: &str| {
            s.close(FILES);
            s.open_file(path);
        },
    }
}

pub fn files_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    ui::explorer::files_sheet(s, get, lens, t, window, hooks(), layer);
    ui::explorer::phone_confirm(s, get, lens, t, layer);
}

pub fn actions_sheet(s: &State, t: &'static Tokens, window: (f32, f32), layer: &mut Vec<El>) {
    let Some(path) = s.phone.file.clone() else { return };
    let Some(entry) = s.session.explorer.tree.entry(&path).cloned() else { return };
    let (renamed, duplicated, deleted) = (path.clone(), path.clone(), path);
    let rows = vec![
        mobile::sheet_row(t, glyph("Edit"), "Rename", false).key("phone-file-rename").on_press(move |s: &mut State, tx: &mut rune::Tx| {
            s.close(FILE_ACTIONS);
            s.session.explorer.step(model::explorer::Event::StartRename(renamed.clone()));
            tx.focus(PHONE_NAME_KEY, false);
        }),
        mobile::sheet_row(t, glyph("Copy"), "Duplicate", false).key("phone-file-duplicate").on_press(move |s: &mut State| {
            s.close(FILE_ACTIONS);
            s.session.explorer.step(model::explorer::Event::Duplicate(duplicated.clone()));
            s.run_explorer_effects();
        }),
        mobile::sheet_row(t, glyph("Trash2"), "Delete", true).key("phone-file-delete").on_press(move |s: &mut State| {
            s.close(FILE_ACTIONS);
            s.session.explorer.step(model::explorer::Event::RequestDelete(deleted.clone()));
        }),
    ];
    crate::phone::sheet(FILE_ACTIONS, entry.name, s)
        .child(rune::col().w_full().items_stretch().children(rows))
        .build(t, window, layer);
}
