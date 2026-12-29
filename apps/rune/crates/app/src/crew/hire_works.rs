//! "Works in" of Code's hire form: the projects and the folders a hire starts with. The projects go out
//! with the hire. A folder can only be given to somebody who is there, so those follow it.

use model::crew_asks::Asks;
use model::crew_folders::{FULL, FileChanges, MAX_FOLDERS, folder_name, short_path, what_it_means};
use model::workspace::normalize_path;
use rune::{El, col, row};
use theme::Tokens;

use super::about::where_rows::{self as rows, Place, plus, room};
use super::editor::{field, locked, note};
use super::form_rows::pressed;
use crate::State;
use crate::new_project::PickFor;

/// Overlay key of the "+ Project" menu.
pub(super) const PROJECT_MENU: &str = "crew-hire-project-menu";
const ADD_PROJECT: &str = "crew-hire-project-add";

/// Where a hire will work.
#[derive(Default)]
pub(crate) struct HireWorks {
    /// Ids of projects.
    pub(super) projects: Vec<String>,
    /// Paths on the crew's computer.
    pub(super) folders: Vec<String>,
}

impl HireWorks {
    pub(super) fn is_empty(&self) -> bool {
        self.projects.is_empty() && self.folders.is_empty()
    }
}

impl State {
    pub(crate) fn hire_folder_picked(&mut self, path: &str) {
        let Some(e) = self.open_hire() else { return };
        let picked = normalize_path(path);
        let list = &mut e.works.folders;
        if list.len() < MAX_FOLDERS && list.iter().all(|other| normalize_path(other) != picked) {
            list.push(path.to_owned());
        }
    }

    fn hire_project(&mut self, id: &str, on: bool) {
        let Some(e) = self.open_hire() else { return };
        e.works.projects.retain(|other| other != id);
        if on {
            e.works.projects.push(id.to_owned());
        }
    }
}

/// "+ Project" and "+ Folder", or why there is none.
fn adds(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let Some(e) = s.crew_ui.editor.as_ref() else { return Vec::new() };
    let off = locked(s) || s.folders_locked();
    let mut out = Vec::new();
    if !rows::projects_left(s, &e.works.projects).is_empty() {
        let open = s.overlays.is_open(PROJECT_MENU);
        out.push(rows::menu_opener(plus(t, ADD_PROJECT, "Project", "Pick a project they work in", phone, off).expanded(open), PROJECT_MENU, off));
    }
    let full = e.works.folders.len() >= MAX_FOLDERS;
    let folder = plus(t, "crew-hire-folder-add", "Folder", "Pick a folder they work in", phone, off || full);
    let folder = if full { folder.help(FULL) } else { folder };
    out.push(rows::picks(folder, off || full, PickFor::HireFolder));
    out
}

fn picked(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let Some(e) = s.crew_ui.editor.as_ref() else { return Vec::new() };
    let off = locked(s);
    let projects = e.works.projects.iter().map(|id| {
        let name = rows::project_name(s, id);
        let place = Place::new(format!("crew-hire-project-{id}"), &name);
        let drop = rows::drops(t, &format!("crew-hire-project-drop-{id}"), &name, phone, off);
        let id = id.clone();
        place.tail(pressed(drop, off, move |s| s.hire_project(&id, false))).row(t, phone)
    });
    let folders = e.works.folders.iter().enumerate().map(|(n, path)| {
        let name = folder_name(path);
        let place = Place::new(format!("crew-hire-folder-{n}"), &name).detail(short_path(path, room(phone)));
        let drop = rows::drops(t, &format!("crew-hire-folder-drop-{n}"), &name, phone, off);
        let path = path.clone();
        let drop = pressed(drop, off, move |s| {
            if let Some(e) = s.open_hire() {
                e.works.folders.retain(|other| *other != path);
            }
        });
        place.tail(drop).row(t, phone)
    });
    projects.chain(folders).collect()
}

/// What it means that a hire has them, once there is one.
fn means(s: &State) -> Option<String> {
    let e = s.crew_ui.editor.as_ref().filter(|e| !e.works.is_empty())?;
    let name = e.name.text.trim();
    let changes = match e.asks(s.crew.asks.as_ref()) {
        _ if e.allow => FileChanges::AsYouChose,
        Asks::SomeThings | Asks::Never => FileChanges::Unasked,
        _ => FileChanges::AskedFirst,
    };
    Some(what_it_means(if name.is_empty() { "Your teammate" } else { name }, true, changes, rows::computer(s)))
}

/// The card of the page: its title with the buttons, and a row for each place. None on an older computer.
pub(super) fn card(s: &State, t: &'static Tokens) -> Vec<El> {
    if !s.crew.takes_folders {
        return Vec::new();
    }
    let cannot = s.folders_from_elsewhere().map(|why| note(t, why, false).key("crew-hire-folders-cannot"));
    let control = row().gap(4.0).items_center().children(if cannot.is_some() { Vec::new() } else { adds(s, t, false) });
    let mut lines = vec![super::code_hire_page::line(t, "code-hire-works-in", "Works in", control)];
    lines.extend(picked(s, t, false));
    let card = ui::settings::card(t, "code-hire-works-card", lines);
    std::iter::once(card).chain(cannot).chain(means(s).map(|words| note(t, words, false).key("crew-hire-works-means"))).collect()
}

/// The same as a field of the phone's form.
pub(super) fn phone_field(s: &State, t: &'static Tokens) -> Option<El> {
    if !s.crew.takes_folders {
        return None;
    }
    let places = picked(s, t, true);
    let card = (!places.is_empty()).then(|| ui::settings::card(t, "code-hire-works-card", places));
    let control = match s.folders_from_elsewhere() {
        Some(why) => note(t, why, true).key("crew-hire-folders-cannot"),
        None => row().w_full().gap(8.0).flex_wrap().children(adds(s, t, true)),
    };
    let body = col().w_full().gap(8.0).children(card).child(control);
    let means = means(s).map(|words| note(t, words, true).key("crew-hire-works-means"));
    Some(field(t, "Works in", true, body.children(means)))
}

/// What "+ Project" opens.
pub(super) fn menu(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    let Some(e) = s.crew_ui.editor.as_ref().filter(|_| s.overlays.is_open(PROJECT_MENU)) else { return };
    rows::project_menu(s, t, PROJECT_MENU, ADD_PROJECT, &e.works.projects, phone, layer, |s, id| s.hire_project(id, true));
}

#[cfg(test)]
#[path = "hire_works_tests.rs"]
mod tests;
