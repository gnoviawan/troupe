//! The projects everybody on the crew knows: the list a person keeps, what is on its way to the
//! computer, and the way back for one that was taken away. Its page is in `page`, the sheet that adds
//! some in `sheet`, and its places on Today, in Code and in first run in `places`.
//!
//! No name and no folder of a project is in a log.

mod page;
mod places;
pub mod scenes;
mod sheet;

use std::collections::{BTreeMap, BTreeSet};

use model::crew::read_only_words;
use model::crew_projects::{Change, FULL, GoesOn, MAX_PROJECTS, after};
use model::crew_requests::{APPROVE_NOT_ALLOWED, Heard};
use model::new_project::derive_name;
use model::projects::Project;
use model::workspace::normalize_path;
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsRequestType};
use ui::overlay::ToastKind;

pub(super) use page::{UNNAMED, pane};
pub(super) use places::{code_card, first_run, today};
pub(super) use sheet::layer;

use super::members::Call;
use super::rooms::words_or;
use crate::State;
use crate::sync::{CLOSED, Pending};

const NOT_BACK: &str = "Could not put it back";
const CANNOT_APPROVE: &str = "This device can't approve, so add projects from one that can.";
const ONLY_WATCHES: &str = "This device can only watch. Add projects on your computer.";
const AGAIN: &str = "That didn't work. Try again.";

/// A folder that is no project on the list of the computer yet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Folder {
    /// The id it will have, or has as an archived project.
    id: String,
    name: String,
    path: String,
    archived: bool,
    /// The computer has it as a project now, and the list of those may not say so yet.
    made: bool,
}

/// The sheet that adds some.
#[derive(Default)]
struct Picker {
    picked: Vec<String>,
    folders: Vec<Folder>,
    find: TextEdit,
    /// What came of the folder that was picked last, when it is no new row.
    said: Option<String>,
}

#[derive(Default)]
pub(crate) struct ProjectsUi {
    /// Not on their way yet: one list goes out at a time.
    next: Vec<Change>,
    out: Option<(u64, Vec<Change>)>,
    /// Folders on their way to become projects, and then ones the crew knows.
    making: Vec<Folder>,
    /// What the button of a notice does, by the notice.
    offered: Vec<(u64, Vec<Change>)>,
    picker: Picker,
}

impl ProjectsUi {
    pub(super) fn unanswered(&self) -> bool {
        self.out.is_some() || !self.next.is_empty() || !self.making.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProjectCall {
    /// The list, by its call.
    List(u64),
    /// A folder that becomes a project, by the id of that.
    Make(String),
}

/// What goes on in a project besides the crew's own work, and the first chat there that waits.
#[derive(Clone, Debug, Default)]
struct Chats {
    goes: GoesOn,
    first: Option<String>,
}

fn named(list: &[Project], id: &str) -> Option<String> {
    list.iter().find(|p| p.id == id).map(|p| p.name.clone())
}

impl State {
    /// The projects as the person has them now, also before the computer said yes.
    pub(super) fn crew_projects(&self) -> Vec<String> {
        let ui = &self.crew_ui.projects;
        let out = ui.out.iter().flat_map(|(_, changes)| changes);
        let list = after(&self.crew.takes.projects.picked, out.chain(&ui.next));
        let making = ui.making.iter().map(|folder| &folder.id).filter(|id| !list.contains(id)).cloned().collect::<Vec<_>>();
        list.into_iter().chain(making).collect()
    }

    /// The ones the computer said the crew knows, without one that is on its way out.
    pub(super) fn everyones_projects(&self) -> Vec<String> {
        let mut list = self.crew_projects();
        list.retain(|id| self.crew_knows(id));
        list
    }

    /// Whether the computer said that the crew knows it.
    fn crew_knows(&self, id: &str) -> bool {
        self.crew.takes.projects.picked.iter().any(|known| known == id)
    }

    /// Why no project can be added from this device, which may still take one away.
    fn projects_from_elsewhere(&self) -> Option<&'static str> {
        if self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly) {
            return Some(ONLY_WATCHES);
        }
        self.crew_ui.approvals.view_only.then_some(CANNOT_APPROVE)
    }

    fn can_add_projects(&self) -> bool {
        self.crew.takes.projects.taken && !self.folders_locked() && self.projects_from_elsewhere().is_none()
    }

    /// The projects of Code that the crew could know and does not.
    fn projects_to_add(&self) -> impl Iterator<Item = &Project> {
        let have = self.crew_projects();
        let all = self.session.projects.store.projects.iter();
        all.filter(move |p| p.path.is_some() && p.is_archived != Some(true) && !have.contains(&p.id))
    }

    /// What goes on in each project. The crew's own chats are not counted: they have pages of their own.
    fn project_chats(&self) -> BTreeMap<String, Chats> {
        let mut out: BTreeMap<String, Chats> = BTreeMap::new();
        let needs = self.needs_you_chats();
        for (chat, project) in needs.iter().filter(|(chat, _)| self.crew.seat(chat).is_none()) {
            let chats = out.entry(project.clone()).or_default();
            chats.goes.needs_you += 1;
            chats.first.get_or_insert_with(|| chat.clone());
        }
        let known: BTreeSet<&String> = self.rail.live.activity.sessions.keys().chain(self.session.chat.acp.sessions.keys()).collect();
        for chat in known {
            if !needs.contains_key(chat)
                && self.chat_turn_busy(chat)
                && self.crew.seat(chat).is_none()
                && let Some(project) = self.chat_project(chat)
            {
                out.entry(project).or_default().goes.at_work += 1;
            }
        }
        out
    }

    /// What goes on in one, in words. A number stays when the link drops, and "nothing" waits until it
    /// is known. None where the computer can't say it.
    fn project_now_words(&self, chats: Option<&Chats>) -> Option<String> {
        let heard = self.rail.live.heard;
        let words = chats.and_then(|chats| chats.goes.words()).filter(|_| heard != Heard::Nothing);
        words.or_else(|| match heard {
            Heard::Answer => Some("Nothing right now".to_owned()),
            Heard::Nothing | Heard::Old => Some("Checking…".to_owned()),
            Heard::HasNone | Heard::Refused => None,
        })
    }

    /// Opens a project in Code, at the chat there that waits for the person when there is one.
    fn open_crew_project(&mut self, id: &str) {
        let first = self.project_chats().remove(id).and_then(|chats| chats.first);
        if self.crew.mode == model::crew::WorkspaceMode::Crew {
            self.switch_workspace(model::crew::WorkspaceMode::Code);
        }
        match first {
            Some(chat) => self.open_needs_you(id, Some(&chat)),
            None => self.select_project(id),
        }
    }

    pub(super) fn take_crew_project(&mut self, id: &str) {
        if self.folders_locked() {
            return;
        }
        let Some(at) = self.crew_projects().iter().position(|other| other == id) else { return };
        let making = &mut self.crew_ui.projects.making;
        if let Some(folder) = making.iter().position(|folder| folder.id == id).map(|at| making.remove(at))
            && !folder.made
        {
            // The crew was not told of it yet, and is not when it is a project.
            return;
        }
        self.change_projects([Change::Take { id: id.to_owned(), at }]);
    }

    fn change_projects(&mut self, changes: impl IntoIterator<Item = Change>) {
        self.crew_ui.projects.next.extend(changes);
        self.send_projects();
    }

    /// The whole list goes out, with every change since the last answer. A change that the computer has
    /// already is done.
    fn send_projects(&mut self) {
        let ready = self.session.status == client::link::Status::Live && self.crew.loaded;
        if !ready || self.crew_ui.projects.out.is_some() || self.crew_ui.projects.next.is_empty() {
            return;
        }
        let changes = std::mem::take(&mut self.crew_ui.projects.next);
        let list = after(&self.crew.takes.projects.picked, &changes);
        if list == self.crew.takes.projects.picked {
            self.offer_projects_back(&changes);
            return;
        }
        log::info!("[crew.projects] sending the list, {} now", list.len());
        let pending = |call| Pending::Crew(Call::Projects(ProjectCall::List(call)));
        let call = self.raw_call_with_command_id("crew_projects_set", json!({ "projects": list }), crate::ids::uuid(), pending);
        self.crew_ui.projects.out = Some((call, changes));
    }

    pub(super) fn crew_projects_reply(&mut self, call: &ProjectCall, result: Result<Option<Value>, WsError>) {
        match call {
            ProjectCall::List(call) => self.projects_kept(*call, result),
            ProjectCall::Make(id) => self.project_made(id, result),
        }
    }

    fn projects_kept(&mut self, call: u64, result: Result<Option<Value>, WsError>) {
        let Some((_, changes)) = self.crew_ui.projects.out.take_if(|(out, _)| *out == call) else { return };
        match result {
            Ok(value) => {
                let list = value.as_ref().and_then(|value| value["projects"].as_array());
                self.crew.takes.projects.picked = match list {
                    Some(list) => list.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                    None => after(&self.crew.takes.projects.picked, &changes),
                };
                self.offer_projects_back(&changes);
                self.made_projects_landed();
            }
            // Nobody knows whether it came through. The next view of the crew says it, and what is
            // missing then goes again.
            Err(e) if e.code == CLOSED => {
                let later = std::mem::replace(&mut self.crew_ui.projects.next, changes);
                self.crew_ui.projects.next.extend(later);
                return;
            }
            Err(e) => self.projects_refused(changes, &e),
        }
        self.send_projects();
    }

    fn projects_refused(&mut self, changes: Vec<Change>, e: &WsError) {
        log::warn!("[crew.projects] the list was not taken: {}", e.code);
        if e.code == APPROVE_NOT_ALLOWED {
            self.crew_ui.approvals.view_only = true;
        }
        self.crew_ui.projects.making.retain(|folder| !changes.iter().any(|change| matches!(change, Change::Add(ids) if ids.contains(&folder.id))));
        let (ids, not): (Vec<&String>, _) = match &changes[..] {
            [Change::Take { .. }, ..] => (changes.iter().filter_map(|c| if let Change::Take { id, .. } = c { Some(id) } else { None }).collect(), "taken away"),
            [Change::Add(_), ..] => (changes.iter().filter_map(|c| if let Change::Add(ids) = c { Some(ids) } else { None }).flatten().collect(), "added"),
            _ => (Vec::new(), ""),
        };
        let title = match &ids[..] {
            [] => NOT_BACK.to_owned(),
            [id] => format!("{} wasn't {not}", named(&self.session.projects.store.projects, id).unwrap_or_else(|| "The project".to_owned())),
            many => format!("{} projects weren't {not}", many.len()),
        };
        // The computer has a sentence of its own for what is wrong with a project.
        let (words, lasting) = match e.code.as_str() {
            code if code.starts_with("CREW_PROJECT") => (e.message.clone(), true),
            APPROVE_NOT_ALLOWED => (CANNOT_APPROVE.to_owned(), true),
            "CREW_READ_ONLY" => (read_only_words(Some(&e.message)).to_owned(), true),
            _ => (words_or(e, AGAIN), false),
        };
        if lasting {
            self.toast_error(&title, &words);
        } else {
            let toast = self.toast_try_again(&title, &words);
            self.crew_ui.projects.offered.push((toast, changes));
        }
    }

    /// Says what the crew no longer knows, with the way back. One that is not in Troupe any more could
    /// not come back.
    fn offer_projects_back(&mut self, changes: &[Change]) {
        let list = &self.session.projects.store.projects;
        // The last one that went is the first that comes back, so that each finds its place.
        let taken = changes.iter().rev().filter_map(|change| match change {
            Change::Take { id, at } => Some((named(list, id)?, Change::Back { id: id.clone(), at: *at })),
            Change::Add(_) | Change::Back { .. } => None,
        });
        let (names, back): (Vec<String>, Vec<Change>) = taken.unzip();
        let title = match &names[..] {
            [] => return,
            [name] => format!("Your crew no longer knows {name}"),
            many => format!("Your crew no longer knows {} projects", many.len()),
        };
        let toast = self.toasts.push(self.now, ToastKind::Message, title, Some("It all stays in Code."));
        // Putting it back adds a project, which not every device may.
        if !self.can_add_projects() {
            return;
        }
        self.toasts.action(toast, "Undo");
        let offered = &mut self.crew_ui.projects.offered;
        offered.retain(|(toast, _)| self.toasts.contains(*toast));
        offered.push((toast, back));
    }

    /// A notice's button was pressed; it does something here when the notice is one of these.
    pub(crate) fn run_projects_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.projects.offered.iter().position(|(on, _)| *on == toast) else { return };
        let (_, changes) = self.crew_ui.projects.offered.remove(at);
        self.toasts.dismiss(toast);
        if self.folders_locked() {
            self.toast_error(NOT_BACK, "The crew can't be changed right now.");
            return;
        }
        self.change_projects(changes);
    }

    /// The crew was read again.
    pub(super) fn projects_watched(&mut self) {
        self.made_projects_landed();
        self.send_projects();
    }

    /// Adds everything that has a tick in the sheet, and closes it.
    fn add_picked_projects(&mut self) {
        let Picker { picked, folders, .. } = std::mem::take(&mut self.crew_ui.projects.picker);
        self.close(sheet::KEY);
        if !self.can_add_projects() {
            return;
        }
        let (new, have): (Vec<String>, Vec<String>) = picked.into_iter().partition(|id| folders.iter().any(|folder| folder.id == *id));
        for folder in folders.into_iter().filter(|folder| new.contains(&folder.id)) {
            self.make_project(folder);
        }
        if !have.is_empty() {
            self.change_projects([Change::Add(have)]);
        }
    }

    /// The folder becomes a project of Code, which does not open there: the person is in Crew.
    fn make_project(&mut self, folder: Folder) {
        let (kind, payload) = if folder.archived {
            (WsRequestType::UpdateProject, json!({ "projectId": folder.id, "isArchived": false }))
        } else {
            let color = self.default_project_colour();
            (WsRequestType::AddProject, json!({ "id": folder.id, "name": folder.name, "path": folder.path, "color": color }))
        };
        log::info!("[crew.projects] a picked folder becomes a project");
        self.call(kind, payload, Pending::Crew(Call::Projects(ProjectCall::Make(folder.id.clone()))));
        self.crew_ui.projects.making.push(folder);
    }

    fn project_made(&mut self, id: &str, result: Result<Option<Value>, WsError>) {
        let Some(at) = self.crew_ui.projects.making.iter().position(|folder| folder.id == id) else { return };
        match result {
            Ok(_) => {
                self.crew_ui.projects.making[at].made = true;
                self.change_projects([Change::Add(vec![id.to_owned()])]);
            }
            Err(e) => {
                log::warn!("[crew.projects] a folder did not become a project: {}", e.code);
                let folder = self.crew_ui.projects.making.remove(at);
                self.toast_error(&format!("{} wasn't added", folder.name), &words_or(&e, "Pick the folder again."));
            }
        }
    }

    /// A folder that is on both lists needs no words of its own any more.
    fn made_projects_landed(&mut self) {
        let (known, listed) = (&self.crew.takes.projects.picked, &self.session.projects.store.projects);
        let landed = |folder: &Folder| known.contains(&folder.id) && listed.iter().any(|p| p.id == folder.id);
        self.crew_ui.projects.making.retain(|folder| !landed(folder));
    }

    /// Opens the sheet that adds some.
    pub(super) fn pick_crew_projects(&mut self) {
        if self.can_add_projects() {
            self.crew_ui.projects.picker = Picker::default();
            self.overlays.open(sheet::KEY);
        }
    }

    /// How many more have room, beside the ones with a tick.
    fn projects_room(&self) -> usize {
        MAX_PROJECTS.saturating_sub(self.crew_projects().len() + self.crew_ui.projects.picker.picked.len())
    }

    fn tick_project(&mut self, id: &str) {
        let room = self.projects_room();
        let picker = &mut self.crew_ui.projects.picker;
        picker.said = None;
        if let Some(at) = picker.picked.iter().position(|other| other == id) {
            picker.picked.remove(at);
        } else if room > 0 {
            picker.picked.push(id.to_owned());
        }
    }

    /// A folder was picked for the sheet: one that is a project already gets its tick, and another
    /// becomes one with "Add".
    pub(crate) fn crew_project_picked(&mut self, path: &str) {
        if !self.overlays.is_open(sheet::KEY) {
            log::info!("[crew.projects] a picked folder found its sheet closed");
            return;
        }
        let key = normalize_path(path);
        let same = |p: &&Project| p.path.as_deref().is_some_and(|path| normalize_path(path) == key);
        let project = self.session.projects.store.projects.iter().find(same).cloned();
        let picker = &self.crew_ui.projects.picker;
        let new = picker.folders.iter().find(|folder| normalize_path(&folder.path) == key).map(|folder| folder.id.clone());
        let id = new.or_else(|| project.as_ref().map(|p| p.id.clone())).unwrap_or_else(crate::ids::uuid);
        let name = project.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| derive_name(path));
        let name = if name.is_empty() { "New Project".to_owned() } else { name };
        let said = if self.crew_projects().contains(&id) {
            Some(format!("Your crew knows {name} already."))
        } else if picker.picked.contains(&id) {
            None
        } else if self.projects_room() == 0 {
            Some(FULL.to_owned())
        } else {
            let archived = project.as_ref().is_some_and(|p| p.is_archived == Some(true));
            let picker = &mut self.crew_ui.projects.picker;
            if (project.is_none() || archived) && !picker.folders.iter().any(|folder| folder.id == id) {
                picker.folders.push(Folder { id: id.clone(), name, path: path.to_owned(), archived, made: false });
            }
            picker.picked.push(id);
            // It may not be among what was searched for.
            picker.find = TextEdit::default();
            None
        };
        self.crew_ui.projects.picker.said = said;
    }

    /// Today does not offer it again on this device. The page in Crew's settings stays.
    fn put_projects_away(&mut self) {
        self.crew.projects_put_away = true;
        self.persist_crew();
    }

    /// Another computer opens, whose projects are others.
    pub(super) fn forget_projects(&mut self) {
        for (toast, _) in std::mem::take(&mut self.crew_ui.projects).offered {
            self.toasts.dismiss(toast);
        }
        self.close(sheet::KEY);
    }
}

#[cfg(test)]
#[path = "projects_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "projects_view_tests.rs"]
mod view_tests;
