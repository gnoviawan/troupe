//! Snapshot scenes of the projects the whole crew knows: their page, the sheet that adds some, and
//! their places on Today, on About, in Code and in first run.

use model::crew::{CrewPage, WorkspaceMode};
use model::crew_projects::{Change, CrewProjects};
use model::crew_requests::Heard;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::{Folder, sheet};
use crate::State;
use crate::crew::apps::SettingsPage;
use crate::crew::where_scenes::{folders_scene, picking};
use crate::new_project::PickFor;

/// Dina's projects in Code, by id, name and the folder in her Code folder.
const CODE: [(&str, &str, &str); 5] = [
    ("shop", "kopi-arunika-web", "kopi-arunika-web"),
    ("labels", "label-printer", "label-printer"),
    ("stock", "stock-sync", "Kopi Arunika/Warehouse/2026/stock-sync"),
    ("menu", "Menu board", "menu-board"),
    ("books", "Bookkeeping export", "bookkeeping-export"),
];

fn project(id: &str, name: &str, folder: &str) -> Value {
    json!({"id": id, "name": name, "color": "blue", "isArchived": false, "path": format!("/Users/dina/Code/{folder}")})
}

/// Code has her projects, and the crew knows the ones in `picked`.
fn knows(s: &mut State, picked: &[&str]) {
    let store = &mut s.session.projects.store;
    store.projects = CODE.map(|(id, name, folder)| serde_json::from_value(project(id, name, folder)).expect("scene project")).into();
    store.active_project_id = "shop".into();
    store.is_loaded = true;
    s.rail.live.heard = Heard::Answer;
    s.session.workspace.activate("shop", None);
    s.crew.takes.projects = CrewProjects { taken: true, picked: picked.iter().map(|id| (*id).to_owned()).collect() };
    let chat = |project: &str, busy: bool, needs: bool| json!({"busy": busy, "needsYou": needs, "projectId": project});
    let chats = [("c1", chat("shop", true, false)), ("c2", chat("shop", true, false)), ("c3", chat("labels", true, true)), ("c4", chat("labels", true, false))];
    for (id, record) in chats {
        let record = serde_json::from_value(record).expect("scene chat");
        s.rail.live.activity.sessions.insert(id.to_owned(), record);
    }
}

/// Crew Settings → Projects with these.
fn page(s: &mut State, picked: &[&str]) {
    super::super::approval_settings_scene(s);
    s.crew_apps.page = SettingsPage::Projects;
    s.crew.enter(CrewPage::Settings);
    knows(s, picked);
}

/// `--scene crew-projects`: three projects, one with a chat that waits.
pub fn scene(s: &mut State) {
    page(s, &["shop", "labels", "stock"]);
}

/// `--scene crew-projects-light`: the same in the light theme, where Mia does not ask.
pub fn light_scene(s: &mut State) {
    scene(s);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("approvals".into(), json!("allowAll"));
    }
    s.dark = false;
}

/// `--scene crew-projects-none`: nothing was picked yet.
pub fn none_scene(s: &mut State) {
    page(s, &[]);
}

/// `--scene crew-projects-gone`: one that was deleted in Code and one that was archived there.
pub fn gone_scene(s: &mut State) {
    page(s, &["shop", "old", "menu"]);
    for menu in s.session.projects.store.projects.iter_mut().filter(|p| p.id == "menu") {
        menu.is_archived = Some(true);
    }
}

/// `--scene crew-projects-full`: as many as there can be.
pub fn full_scene(s: &mut State) {
    page(s, &["shop", "labels", "stock", "menu", "books"]);
    let more = ["Loyalty cards", "Price lists", "Newsletter", "Recipe book", "Roasting log", "Photo picker", "Wholesale portal"];
    for name in more {
        let id = name.to_lowercase().replace(' ', "-");
        s.session.projects.store.projects.push(serde_json::from_value(project(&id, name, &id)).expect("scene project"));
        s.crew.takes.projects.picked.push(id);
    }
}

/// `--scene crew-projects-cannot`: this device may not approve, so it adds none.
pub fn cannot_scene(s: &mut State) {
    scene(s);
    s.crew_ui.approvals.view_only = true;
}

/// `--scene crew-projects-older`: the computer runs a Troupe from before this.
pub fn older_scene(s: &mut State) {
    page(s, &[]);
    s.crew.takes.projects.taken = false;
}

/// `--scene crew-projects-adding`: a folder becomes a project, and another project is on its way.
pub fn adding_scene(s: &mut State) {
    scene(s);
    let ui = &mut s.crew_ui.projects;
    ui.out = Some((0, vec![Change::Add(vec!["menu".into()])]));
    let path = "/Users/dina/Documents/Price lists".to_owned();
    ui.making.push(Folder { id: "prices".into(), name: "Price lists".into(), path, archived: false, made: false });
}

/// `--scene crew-projects-taken`: one was taken away a moment ago.
pub fn taken_scene(s: &mut State) {
    page(s, &["shop", "stock"]);
    s.offer_projects_back(&[Change::Take { id: "labels".into(), at: 1 }]);
}

/// `--scene crew-projects-failed`: the computer could not keep the change.
pub fn failed_scene(s: &mut State) {
    scene(s);
    let refused = WsError { code: "CREW_WRITE_FAILED".into(), message: String::new(), details: None };
    s.projects_refused(vec![Change::Add(vec!["menu".into()])], &refused);
}

/// `--scene crew-projects-add`: the sheet, with two picked.
pub fn add_scene(s: &mut State) {
    page(s, &["shop"]);
    s.overlays.open(sheet::KEY);
    s.crew_ui.projects.picker.picked = vec!["labels".into(), "menu".into()];
}

/// `--scene crew-projects-add-light`: the same in the light theme.
pub fn add_light_scene(s: &mut State) {
    add_scene(s);
    s.dark = false;
}

/// `--scene crew-projects-add-folder`: a folder that is no project yet, over the sheet.
pub fn add_folder_scene(s: &mut State) {
    add_scene(s);
    picking(s, PickFor::CrewProject);
}

/// `--scene crew-about-projects`: what Mia knows because everyone does, and a project of her own.
pub fn about_scene(s: &mut State) {
    folders_scene(s);
    knows(s, &["shop", "labels"]);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("worksIn".into(), json!(["menu", "labels"]));
    }
}

/// `--scene code-crew-about-projects`: the same page in Code.
pub fn code_about_scene(s: &mut State) {
    crate::crew::where_scenes::code_folders_scene(s);
    knows(s, &["shop", "labels"]);
    if let Some(mia) = s.crew.members.iter_mut().find(|m| m.id == "mia") {
        mia.rest.insert("worksIn".into(), json!(["menu"]));
    }
}

/// `--scene crew-today-projects`: Today with four, of which three have room.
pub fn today_scene(s: &mut State) {
    super::super::today_quiet_scene(s);
    knows(s, &["shop", "labels", "stock", "menu"]);
}

/// `--scene crew-today-projects-offer`: nobody picked any yet.
pub fn today_offer_scene(s: &mut State) {
    super::super::today_quiet_scene(s);
    knows(s, &[]);
}

/// `--scene code-crew-home-projects`: Crew's page in Code, whose projects these are.
pub fn code_home_scene(s: &mut State) {
    super::super::code_home_scene(s);
    knows(s, &["shop", "labels", "stock"]);
}

/// `--scene crew-first-apps-projects`: first run's last step, with one picked.
pub fn first_run_scene(s: &mut State) {
    super::super::apps_step_scene(s);
    knows(s, &["shop"]);
    s.crew.mode = WorkspaceMode::Code;
}

/// `--scene crew-first-apps-projects-none`: the same before anything was picked.
pub fn first_run_none_scene(s: &mut State) {
    first_run_scene(s);
    s.crew.takes.projects.picked.clear();
}
