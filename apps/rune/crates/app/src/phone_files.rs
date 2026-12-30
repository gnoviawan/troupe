//! The phone's Files sheet (`MobileFileExplorer`) over the explorer state, and its row actions
//! sheet: Rename, Duplicate and Delete, the delete asking first.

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
    /// The stored folder is known, or can't be read: a move may be stored.
    read: bool,
    saved: Option<String>,
}

fn folder_key(project: &str) -> String {
    format!("mobile-file-explorer/{project}")
}

impl State {
    /// The first time the sheet opens in a project, the folder it showed last is read.
    fn remember_phone_folder(&mut self) {
        let Some(project) = self.active_project().map(|p| p.id.clone()) else { return };
        if self.phone.folder.project == project {
            return;
        }
        self.phone.folder = FolderMemory { project: project.clone(), ..FolderMemory::default() };
        self.session.explorer.phone_dir = None;
        let key = self.device_key(&folder_key(&project));
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::PhoneFolder(project));
    }

    /// The stored folder came: the sheet goes there, unless the user moved on or it lies outside
    /// the project now.
    pub(crate) fn phone_folder_read(&mut self, project: &str, result: Result<Option<Value>, WsError>) {
        if self.phone.folder.project != project {
            return;
        }
        self.phone.folder.read = true;
        let stored = match result {
            Ok(reply) => crate::sync::stored_value(reply).and_then(|v| v.as_str().map(str::to_owned)),
            Err(e) => return log::warn!("[files] the last folder could not be read: {}", e.code),
        };
        let Some(folder) = stored else { return };
        let root = self.session.explorer.tree.root.clone().unwrap_or_default();
        let climbs = folder.split(['/', '\\']).any(|part| part == "..");
        if climbs || !model::explorer::is_within(&folder, &root) {
            return log::warn!("[files] the last folder is outside the project; showing the project's");
        }
        self.phone.folder.saved = Some(folder.clone());
        if self.overlays.is_open(FILES) && self.session.explorer.phone_folder().as_deref() == Some(root.as_str()) {
            self.session.explorer.browse(folder);
            self.run_explorer_effects();
        }
    }

    /// A move in the open sheet is stored.
    pub(crate) fn phone_folder_tick(&mut self) {
        if !self.phone.folder.read || !self.overlays.is_open(FILES) || self.active_project().is_none_or(|p| p.id != self.phone.folder.project) {
            return;
        }
        let shown = self.session.explorer.phone_folder();
        let before = self.phone.folder.saved.as_ref().or(self.session.explorer.tree.root.as_ref());
        if shown.is_none() || shown.as_ref() == before {
            return;
        }
        self.phone.folder.saved.clone_from(&shown);
        let key = folder_key(&self.phone.folder.project);
        self.write(&key, Value::from(shown), Pending::Write(self.device_key(&key)));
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
