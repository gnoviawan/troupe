//! The folders a person gives a teammate: what is on its way to the computer, what it would not take,
//! and the way back for one that was taken away. The rows are in `about_where`.
//!
//! No path and no name of a folder is in a log, so [`Call::Folder`] names a request by its call only.

use model::crew::{member_string_list, read_only_words};
use model::crew_folders::{self as folders, CrewFolder, CrewFolders, folder_name};
use model::crew_requests::APPROVE_NOT_ALLOWED;
use model::workspace::normalize_path;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsErrorCode};
use ui::overlay::ToastKind;

use super::about_state::AboutTab;
use super::members::Call;
use super::rooms::words_or;
use crate::State;
use crate::new_project::{PICKER, PickFor};
use crate::sync::{CLOSED, Pending};

const NOT_BACK: &str = "Could not put it back";
const CANNOT_APPROVE: &str = "This device can't approve, so add folders from one that can.";
const ONLY_WATCHES: &str = "This device can only watch. Add folders on your computer.";

enum Change {
    /// A folder is given. `instead` is the id of the one whose place it takes.
    Give { path: String, instead: Option<String> },
    Take(CrewFolder),
    /// Undo of a [`Change::Take`].
    Back(CrewFolder),
}

struct Sent {
    call: u64,
    member: String,
    change: Change,
    /// The ids of the folders the teammate had when it went out.
    had: Vec<String>,
    /// From the hire form: it waits for a lost link, and nobody looks at its row.
    hired: bool,
}

/// What the computer would not do, for the row it was about.
pub(super) struct Refused {
    member: String,
    /// The folder that has the row. None for one that was to be new.
    pub(super) at: Option<String>,
    pub(super) path: String,
    pub(super) words: String,
}

/// The row of the last change. It keeps its height until the page opens again, so nothing under it moves.
struct Last {
    member: String,
    folder: String,
    /// The folder that was picked was theirs already.
    found: bool,
}

/// What the button of a notice puts back.
enum Gone {
    Folder(CrewFolder),
    Project(String),
}

#[derive(Default)]
pub(crate) struct FoldersUi {
    sent: Vec<Sent>,
    refused: Option<Refused>,
    last: Option<Last>,
    /// A project on its way out, by teammate and id.
    project_leaves: Option<(String, String)>,
    /// By the notice that offers it.
    offered: Vec<(u64, String, Gone)>,
    /// Picked in the hire form, by teammate and path. They go out one after the other.
    waiting: Vec<(String, String)>,
}

/// A folder that was picked and is not the teammate's yet.
pub(super) struct Coming<'a> {
    pub(super) path: &'a str,
    /// The folder whose row says it. None for a new one.
    pub(super) at: Option<&'a str>,
}

impl FoldersUi {
    /// The page was opened anew.
    pub(super) fn looked_away(&mut self) {
        self.refused = None;
        self.last = None;
    }

    pub(super) fn put_away(&mut self) {
        self.refused = None;
    }

    pub(super) fn refused(&self, member: &str) -> Option<&Refused> {
        self.refused.as_ref().filter(|refused| refused.member == member)
    }

    pub(super) fn is_last(&self, member: &str, folder: &str) -> bool {
        self.last.as_ref().is_some_and(|last| last.member == member && last.folder == folder)
    }

    pub(super) fn found(&self, member: &str, folder: &str) -> bool {
        self.is_last(member, folder) && self.last.as_ref().is_some_and(|last| last.found)
    }

    pub(super) fn unanswered(&self) -> bool {
        !self.sent.is_empty() || !self.waiting.is_empty()
    }

    fn giving(&self, member: &str) -> Option<&Sent> {
        self.sent.iter().find(|sent| sent.member == member && matches!(sent.change, Change::Give { .. }))
    }
}

impl State {
    /// Why no folder can be given from this device, which may still take one away.
    pub(super) fn folders_from_elsewhere(&self) -> Option<&'static str> {
        if self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly) {
            return Some(ONLY_WATCHES);
        }
        self.crew_ui.approvals.view_only.then_some(CANNOT_APPROVE)
    }

    /// Nothing about the folders can be changed here.
    pub(super) fn folders_locked(&self) -> bool {
        self.crew.read_only || self.crew_apps_view_only().is_some()
    }

    /// The folders of `member` as the page shows them: without one that is on its way out.
    pub(super) fn folders_of(&self, member: &str) -> Vec<CrewFolder> {
        let leaves = |id: &str| {
            let of = |sent: &Sent| matches!(&sent.change, Change::Take(folder) if folder.id == id) && sent.member == member;
            self.crew_ui.folders.sent.iter().any(of)
        };
        let mut list = self.crew.members.iter().find(|m| m.id == member).map(folders::folders).unwrap_or_default();
        list.retain(|folder| !leaves(&folder.id));
        list
    }

    /// The folder that is on its way to `member`. The new list can be here before the answer is, and then
    /// the folder has its own row.
    pub(super) fn folder_coming(&self, member: &str) -> Option<Coming<'_>> {
        let sent = self.crew_ui.folders.giving(member)?;
        let Change::Give { path, instead } = &sent.change else { return None };
        let list = self.folders_of(member);
        let landed = list.iter().any(|folder| !sent.had.contains(&folder.id));
        (!landed).then_some(Coming { path, at: instead.as_deref() })
    }

    /// The title of the picker, when it is open for a folder of a teammate.
    pub(crate) fn folder_picker_title(&self, pick_for: &PickFor) -> Option<String> {
        let name = match pick_for {
            PickFor::TeammateFolder { member, .. } => self.crew_name(member),
            PickFor::HireFolder => {
                let typed = self.crew_ui.editor.as_ref().map_or("", |e| e.name.text.trim());
                if typed.is_empty() { "your teammate".to_owned() } else { typed.to_owned() }
            }
            PickFor::CrewProject => "your crew".to_owned(),
            _ => return None,
        };
        Some(format!("A folder for {name}"))
    }

    pub(crate) fn teammate_folder_picked(&mut self, member: &str, instead: Option<String>, path: &str) {
        if self.folders_locked() || self.crew_ui.folders.giving(member).is_some() {
            return;
        }
        self.send_folder(member, Change::Give { path: path.to_owned(), instead }, false);
    }

    pub(super) fn take_folder_away(&mut self, member: &str, id: &str) {
        if self.folders_locked() {
            return;
        }
        let Some(folder) = self.folders_of(member).into_iter().find(|folder| folder.id == id) else { return };
        self.send_folder(member, Change::Take(folder), false);
    }

    pub(super) fn take_project_away(&mut self, member: &str, project: &str) {
        if self.folders_locked() || self.crew_ui.mutation_pending {
            return;
        }
        self.toggle_member_list(member, "worksIn", project, false);
        self.crew_ui.folders.project_leaves = Some((member.to_owned(), project.to_owned()));
    }

    fn send_folder(&mut self, member: &str, change: Change, hired: bool) {
        let had = self.folders_of(member).into_iter().map(|folder| folder.id).collect();
        let (kind, payload, doing) = match &change {
            Change::Give { path, instead } => {
                let mut payload = json!({"memberId": member, "path": path});
                if let Some(id) = instead {
                    payload["insteadOf"] = json!(id);
                }
                ("crew_folder_add", payload, "giving")
            }
            Change::Take(folder) => ("crew_folder_remove", json!({"memberId": member, "folderId": folder.id}), "taking away"),
            Change::Back(folder) => {
                ("crew_folder_remove", json!({"memberId": member, "folderId": folder.id, "undone": true}), "putting back")
            }
        };
        log::info!("[crew.about] {doing} a folder of a member");
        self.crew_ui.folders.looked_away();
        // With an id of its own the link settles it as `closed`, also when it is replaced.
        let call = self.raw_call_with_command_id(kind, payload, crate::ids::uuid(), |call| Pending::Crew(Call::Folder(call)));
        self.crew_ui.folders.sent.push(Sent { call, member: member.to_owned(), change, had, hired });
    }

    pub(super) fn crew_folder_reply(&mut self, call: u64, result: Result<Option<Value>, WsError>) {
        let Some(at) = self.crew_ui.folders.sent.iter().position(|sent| sent.call == call) else { return };
        let sent = self.crew_ui.folders.sent.remove(at);
        match result {
            Ok(value) => self.folder_changed(sent, value),
            Err(refused) => {
                log::warn!("[crew.about] a change of the folders of a member failed: {}", refused.code);
                self.folder_refused(sent, &refused);
                if refused.code == CLOSED {
                    // The next view of the crew says when there is a link again.
                    return;
                }
            }
        }
        self.send_waiting_folders();
    }

    fn folder_changed(&mut self, sent: Sent, value: Option<Value>) {
        let answer: Option<CrewFolders> = value.and_then(|value| serde_json::from_value(value).ok());
        if let Some(answer) = &answer
            && let Some(member) = self.crew.members.iter_mut().find(|m| m.id == answer.member_id)
        {
            folders::set_folders(member, &answer.folders);
        }
        match sent.change {
            Change::Give { instead, .. } => {
                let Some(folder) = answer.and_then(|answer| answer.folder_id).filter(|_| !sent.hired) else { return };
                let found = sent.had.contains(&folder) && instead.as_deref() != Some(folder.as_str());
                self.crew_ui.folders.last = Some(Last { member: sent.member, folder, found });
            }
            Change::Take(folder) => self.offer_folder_undo(sent.member, Gone::Folder(folder)),
            Change::Back(_) => {}
        }
    }

    fn folder_refused(&mut self, sent: Sent, refused: &WsError) {
        if refused.code == APPROVE_NOT_ALLOWED {
            self.crew_ui.approvals.view_only = true;
        }
        let Sent { member, change, hired, .. } = sent;
        let (at, path, not) = match change {
            Change::Give { path, .. } if hired && refused.code == CLOSED => {
                self.crew_ui.folders.waiting.push((member, path));
                return;
            }
            Change::Give { path, instead } => (instead, path, "wasn't added"),
            // Somebody else was first.
            Change::Take(_) if refused.code == WsErrorCode::NotFound.as_str() => return,
            Change::Take(folder) => (Some(folder.id), folder.path, "wasn't taken away"),
            Change::Back(folder) => {
                self.folder_not_back(member, folder, refused);
                return;
            }
        };
        let words = folder_refusal(refused);
        let shown = self.about_member_id().as_deref() == Some(member.as_str()) && self.crew_ui.about_tab == AboutTab::Job;
        if hired || !shown {
            self.toast_error(&format!("{} {not}", folder_name(&path)), &words);
            return;
        }
        let ui = &mut self.crew_ui.folders;
        ui.last = at.clone().map(|folder| Last { member: member.clone(), folder, found: false });
        ui.refused = Some(Refused { member, at, path, words });
    }

    /// The host forgets what was taken away when it ends. Then the folder is given again.
    fn folder_not_back(&mut self, member: String, folder: CrewFolder, refused: &WsError) {
        let here = self.crew.members.iter().any(|m| m.id == member);
        if refused.code == WsErrorCode::NotFound.as_str() && here {
            self.send_folder(&member, Change::Give { path: folder.path, instead: None }, false);
            return;
        }
        let words = folder_refusal(refused);
        if refused.code == APPROVE_NOT_ALLOWED || !here {
            self.toast_error(NOT_BACK, &words);
            return;
        }
        let toast = self.toast_try_again(NOT_BACK, &words);
        self.crew_ui.folders.offered.push((toast, member, Gone::Folder(folder)));
    }

    fn offer_folder_undo(&mut self, member: String, gone: Gone) {
        let title = format!("{} no longer looks there", self.crew_name(&member));
        let toast = self.toasts.push(self.now, ToastKind::Message, title, Some("From the next message on. The files stay."));
        // Putting it back gives a folder, which not every device may.
        if self.folders_from_elsewhere().is_some() {
            return;
        }
        self.toasts.action(toast, "Undo");
        let offered = &mut self.crew_ui.folders.offered;
        offered.retain(|(toast, ..)| self.toasts.contains(*toast));
        offered.push((toast, member, gone));
    }

    /// A notice's button was pressed; it does something here when the notice is one of these.
    pub(crate) fn run_folder_undo(&mut self, toast: u64) {
        let Some(at) = self.crew_ui.folders.offered.iter().position(|(on, ..)| *on == toast) else { return };
        let project = matches!(self.crew_ui.folders.offered[at].2, Gone::Project(_));
        // Another change of a teammate is on its way, and the host takes one at a time.
        if project && self.crew_ui.mutation_pending {
            return;
        }
        let (_, member, gone) = self.crew_ui.folders.offered.remove(at);
        self.toasts.dismiss(toast);
        if self.folders_locked() {
            self.toast_error(NOT_BACK, "The crew can't be changed right now.");
        } else if !self.crew.members.iter().any(|m| m.id == member) {
            self.toast_error(NOT_BACK, "This teammate isn't on your crew any more.");
        } else {
            match gone {
                Gone::Folder(folder) => self.send_folder(&member, Change::Back(folder), false),
                Gone::Project(project) => self.toggle_member_list(&member, "worksIn", &project, true),
            }
        }
    }

    /// The crew was read again.
    pub(super) fn folders_watched(&mut self) {
        let ui = &mut self.crew_ui.folders;
        if let Some((member, project)) = ui.project_leaves.take() {
            let has = |m: &model::crew::CrewMemberView| m.id == member && member_string_list(m, "worksIn").contains(&project);
            if !self.crew.members.iter().any(has) {
                self.offer_folder_undo(member, Gone::Project(project));
            } else if self.crew_ui.mutation_pending {
                ui.project_leaves = Some((member, project));
            }
        }
        let members = &self.crew.members;
        self.crew_ui.folders.waiting.retain(|(member, _)| members.iter().any(|m| m.id == *member));
        // The link closed on it, and it came through.
        let landed = self.crew_ui.folders.refused.as_ref().is_some_and(|refused| {
            let path = normalize_path(&refused.path);
            refused.at.is_none() && self.folders_of(&refused.member).iter().any(|folder| normalize_path(&folder.path) == path)
        });
        if landed {
            self.crew_ui.folders.refused = None;
        }
        self.send_waiting_folders();
    }

    /// The host has the teammate the form was for.
    pub(super) fn folders_after_hire(&mut self, member: &str, picked: Vec<String>) {
        self.crew_ui.folders.waiting.extend(picked.into_iter().map(|path| (member.to_owned(), path)));
        self.send_waiting_folders();
    }

    /// One folder at a time for each teammate: the host may have to ask the person at the computer.
    fn send_waiting_folders(&mut self) {
        if self.session.status != client::link::Status::Live || !self.crew.loaded {
            return;
        }
        let members = &self.crew.members;
        let ui = &mut self.crew_ui.folders;
        let mut next: Vec<(String, String)> = Vec::new();
        for (member, path) in std::mem::take(&mut ui.waiting) {
            let here = members.iter().any(|m| m.id == member);
            if !here || ui.giving(&member).is_some() || next.iter().any(|(other, _)| *other == member) {
                ui.waiting.push((member, path));
            } else {
                next.push((member, path));
            }
        }
        for (member, path) in next {
            self.send_folder(&member, Change::Give { path, instead: None }, true);
        }
    }

    /// For a scene: a folder at `path` is on its way, or `refused` is why it did not come.
    pub(super) fn show_picked_folder(&mut self, member: &str, path: &str, refused: Option<&str>) {
        let had = self.folders_of(member).into_iter().map(|folder| folder.id).collect();
        let (member, path) = (member.to_owned(), path.to_owned());
        let ui = &mut self.crew_ui.folders;
        match refused {
            Some(words) => ui.refused = Some(Refused { member, at: None, path, words: words.to_owned() }),
            None => ui.sent.push(Sent { call: 0, member, change: Change::Give { path, instead: None }, had, hired: false }),
        }
    }

    /// Another computer opens. A folder of this one is no folder there.
    pub(super) fn forget_folders(&mut self) {
        for (toast, ..) in std::mem::take(&mut self.crew_ui.folders).offered {
            self.toasts.dismiss(toast);
        }
        if self.new_project.pick_for.as_ref().is_some_and(PickFor::for_teammate) {
            self.close(PICKER);
        }
    }
}

/// Why the computer would not take it. It has a sentence of its own for what is wrong with a folder.
fn folder_refusal(refused: &WsError) -> String {
    match refused.code.as_str() {
        code if code.starts_with("CREW_FOLDER_") => refused.message.clone(),
        APPROVE_NOT_ALLOWED => CANNOT_APPROVE.to_owned(),
        "CREW_READ_ONLY" => read_only_words(Some(&refused.message)).to_owned(),
        _ => words_or(refused, "That didn't work. Try again."),
    }
}

#[cfg(test)]
#[path = "member_folders_tests.rs"]
mod tests;
