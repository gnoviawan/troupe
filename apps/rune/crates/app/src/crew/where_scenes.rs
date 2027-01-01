//! Snapshot scenes of "Where Mia works": the folders a person gave, on About and in Code's hire form.

use serde_json::{Value, json};

use super::about_scenes::mia;
use super::about_state::AboutTab;
use crate::State;
use crate::new_project::{PICKER, PickFor};

const DOCUMENTS: &str = "/Users/dina/Documents";
const LONG: &str = "Kopi Arunika/Bookkeeping/2026/Fourth quarter/Supplier contracts and price agreements";
const PASSWORDS: &str = "This folder belongs to Troupe or holds passwords. Pick another one.";

fn folder(id: &str, path: &str) -> Value {
    let name = path.rsplit('/').next().unwrap_or(path);
    json!({"id": id, "path": format!("{DOCUMENTS}/{path}"), "name": name, "addedAt": 1_760_000_000_000_u64})
}

/// Mia has these, on a computer that takes folders.
fn has(s: &mut State, folders: &[Value]) {
    s.crew.takes.folders = true;
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("folders".into(), json!(folders));
    }
}

/// `--scene crew-about-folders`: two folders beside Mia's own, one with a long name and a long way to it.
pub fn folders_scene(s: &mut State) {
    mia(s, AboutTab::Job);
    has(s, &[folder("invoices", "Invoices 2026"), folder("contracts", LONG)]);
}

/// `--scene crew-about-folders-light`: the same in the light theme.
pub fn folders_light_scene(s: &mut State) {
    folders_scene(s);
    s.dark = false;
}

/// `--scene crew-about-folders-indonesian`: folders with names in another language.
pub fn folders_indonesian_scene(s: &mut State) {
    mia(s, AboutTab::Job);
    has(s, &[folder("faktur", "Faktur 2026"), folder("kontrak", "Kopi Arunika/Pembukuan/2026/Triwulan empat/Kontrak pemasok dan daftar harga")]);
}

/// `--scene crew-about-folders-none`: nothing was given yet.
pub fn folders_none_scene(s: &mut State) {
    mia(s, AboutTab::Job);
    has(s, &[]);
}

/// `--scene crew-about-folders-adding`: one is on its way, to a computer that may ask the person at it.
pub fn folders_adding_scene(s: &mut State) {
    folders_scene(s);
    s.session.composer.selector.acp_catalog = Some(json!({"host": {"os": "macos"}}));
    s.show_picked_folder("mia", "/Users/dina/Documents/Photos of the shop", None);
}

/// `--scene crew-about-folders-refused`: the computer would not take the one that was picked.
pub fn folders_refused_scene(s: &mut State) {
    folders_scene(s);
    s.show_picked_folder("mia", "/Users/dina/.ssh", Some(PASSWORDS));
}

/// `--scene crew-about-folders-gone`: one of them is not there, and what there is to do about it.
pub fn folders_gone_scene(s: &mut State) {
    let mut gone = folder("invoices", "Invoices 2026");
    gone["missing"] = json!(true);
    mia(s, AboutTab::Job);
    has(s, &[gone, folder("contracts", LONG)]);
    s.overlays.open("crew-about-where-menu-invoices");
}

/// `--scene crew-about-folders-full`: as many as there can be, for one who does not ask before a change.
pub fn folders_full_scene(s: &mut State) {
    mia(s, AboutTab::Job);
    let names = ["Invoices 2026", "Photos of the shop", "Price lists", "Suppliers", "Wholesale"];
    has(s, &names.map(|name| folder(&name.to_lowercase().replace(' ', "-"), name)));
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("approvals".into(), json!("allowAll"));
    }
}

/// `--scene crew-about-folders-cannot`: this device may not approve, so it gives nobody a folder.
pub fn folders_cannot_scene(s: &mut State) {
    folders_scene(s);
    s.crew_ui.approvals.view_only = true;
}

/// The folders in Dina's Documents, in the picker for `pick_for`.
pub(super) fn picking(s: &mut State, pick_for: PickFor) {
    s.new_project.pick_for = Some(pick_for);
    let session = s.new_project.picker.load(DOCUMENTS);
    let dir = |name: &str| json!({"name": name, "path": format!("{DOCUMENTS}/{name}"), "type": "directory"});
    let dirs = ["Invoices 2026", "Kopi Arunika", "Photos of the shop", "Price lists"].map(dir);
    s.new_project.picker.listed(session, DOCUMENTS, Ok(json!(dirs)));
    s.overlays.open(PICKER);
}

/// `--scene crew-about-folders-pick`: the picker, for a crew on another computer.
pub fn folders_pick_scene(s: &mut State) {
    folders_none_scene(s);
    super::rail_scenes::computers(s);
    s.host_switcher.active_host_id = "shop-mac".into();
    picking(s, PickFor::TeammateFolder { member: "mia".into(), instead: None });
}

/// `--scene code-crew-about-folders`: the same page in Code, where a project can be given too.
pub fn code_folders_scene(s: &mut State) {
    super::code_tab_scenes::code_about_scene(s);
    let projects = &mut s.session.projects.store.projects;
    projects[0].path = Some("/Users/dina/Code/kopi-arunika-web".into());
    let labels = json!({"id": "labels", "name": "label-printer", "color": "green", "isArchived": false, "path": "/Users/dina/Code/label-printer"});
    projects.push(serde_json::from_value(labels).expect("scene project"));
    has(s, &[folder("invoices", "Invoices 2026")]);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("worksIn".into(), json!(["shop"]));
    }
}

/// `--scene code-crew-hire-folders`: a hire that will work in a project and in a folder.
pub fn code_hire_folders_scene(s: &mut State) {
    super::code_scenes::code_hire_profile_scene(s);
    s.crew.takes.folders = true;
    if let Some(e) = &mut s.crew_ui.editor {
        e.works.projects = vec!["shop".into()];
        e.works.folders = vec![format!("{DOCUMENTS}/Invoices 2026")];
    }
}
