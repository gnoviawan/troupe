//! Groups in the app: the new group form, what is open on a group's page, and the two host
//! commands. The host owns the groups. A change shows at once, and the host's answer or the next
//! Crew frame settles it.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::{CrewPage, WorkspaceMode, clip_bytes};
use model::crew_groups::{
    Answers, Change, CrewGroupView, DEFAULT_HOPS, MAX_BRIEF_BYTES, MAX_MEMBERS, MAX_NAME_CHARS, NEW_GROUP_MEMBERS, group_id,
    host_knows_answers, host_knows_approvals,
};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError};

use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

const UPSERT: &str = "crew_group_upsert";
const DELETE: &str = "crew_group_delete";
/// Another device changed the group since this one read it.
const CONFLICT: &str = "REVISION_CONFLICT";
const CANNOT_CHANGE: &str = "This device can't change groups.";
const CANNOT_ALLOW: &str = "This device can't turn that on.";
const NOT_ANSWERED: &str = "The connection dropped before this finished. Try again.";
const TOO_FEW: &str = "A group needs at least 2 teammates.";
pub(super) const FULL: &str = "A group can have 32 teammates.";

/// Overlay keys of the menus on the group surfaces.
pub(super) const NEW_ANSWERS: &str = "crew-group-new-answers";
pub(super) const NEW_LEAD: &str = "crew-group-new-lead";
pub(super) const NEW_HOPS: &str = "crew-group-new-hops";
pub(super) const ANSWERS: &str = "crew-group-answers";
pub(super) const LEAD: &str = "crew-group-lead";
pub(super) const HOPS: &str = "crew-group-hops";
pub(super) const ADD: &str = "crew-group-add";
/// A phone's menu in the header of the conversation.
pub(super) const MENU: &str = "crew-group-menu";

/// The new group form.
pub(crate) struct Draft {
    pub name: TextEdit,
    /// Words in the search over a long crew.
    pub find: TextEdit,
    /// Member ids in the order they were picked.
    pub picked: Vec<String>,
    /// As it was picked. What an older host has of it is for [`State::new_group_answers`] to say.
    pub answers: Answers,
    /// Who was picked to lead, else whoever was picked first does.
    pub lead: Option<String>,
    pub hops: u8,
    pub just_do_it: bool,
    pub error: Option<String>,
    pub saving: bool,
    /// The id this group was sent under, until the host refuses it. A retry after a dropped
    /// link sends the same id, so the group is never made twice.
    id: Option<String>,
}

impl Draft {
    fn new() -> Self {
        Self {
            name: TextEdit::new(""),
            find: TextEdit::new(""),
            picked: Vec::new(),
            answers: Answers::default(),
            lead: None,
            hops: DEFAULT_HOPS,
            just_do_it: false,
            error: None,
            saving: false,
            id: None,
        }
    }

    pub fn lead(&self) -> Option<&String> {
        if self.answers == Answers::Named {
            return None;
        }
        self.lead.as_ref().filter(|id| self.picked.contains(id)).or(self.picked.first())
    }

    /// What the group still needs before it can be made.
    pub fn missing(&self) -> Option<&'static str> {
        match (name_ok(&self.name.text), self.picked.len() >= NEW_GROUP_MEMBERS) {
            (true, true) => None,
            (false, true) => Some("Give the group a name."),
            (true, false) => Some("Pick 2 teammates or more."),
            (false, false) => Some("Give the group a name and pick 2 teammates or more."),
        }
    }

    /// Something would be lost if the form closed now. A save on the wire still lands.
    pub fn filled(&self) -> bool {
        let changed = self.hops != DEFAULT_HOPS || self.just_do_it || self.answers != Answers::default();
        !self.saving && (changed || !self.picked.is_empty() || !self.name.text.trim().is_empty())
    }

    pub fn toggle(&mut self, id: &str) {
        self.error = None;
        if let Some(at) = self.picked.iter().position(|picked| picked == id) {
            self.picked.remove(at);
        } else if self.picked.len() < MAX_MEMBERS {
            self.picked.push(id.to_owned());
        } else {
            self.error = Some(FULL.to_owned());
        }
    }
}

/// Words being typed over what the host has: a group's name, or what everyone in it knows.
pub(crate) struct Typed {
    pub edit: TextEdit,
    /// The host's text the edit started from.
    opened: String,
}

impl Typed {
    pub fn dirty(&self) -> bool {
        self.edit.text.trim() != self.opened.trim()
    }

    /// Another device changed the text while this one was typing.
    pub fn changed_elsewhere(&self, host: &str) -> bool {
        self.dirty() && host.trim() != self.opened.trim()
    }

    /// Take the host's text, unless there is typing it would replace.
    fn follow(&mut self, host: &str) {
        if self.edit.text.trim() == host.trim() {
            self.opened = host.to_owned();
        } else if !self.dirty() {
            // In place: the field may have the keyboard.
            self.edit.replace_text(host);
            self.opened = host.to_owned();
        }
    }

    fn of(host: &str) -> Self {
        Self { edit: TextEdit::new(host), opened: host.to_owned() }
    }

    fn clip(&mut self) {
        let clipped = clip_bytes(&self.edit.text, MAX_BRIEF_BYTES);
        if clipped.len() != self.edit.text.len() {
            let clipped = clipped.to_owned();
            self.edit.amend_text(clipped);
        }
    }
}

/// A group command on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GroupCall {
    Create(String),
    Change,
    Delete(String),
}

#[derive(Default)]
pub(crate) struct GroupsUi {
    pub draft: Option<Draft>,
    /// The group whose page shows About.
    pub about: Option<String>,
    /// "Why?" is open under "Before anyone acts".
    pub why: bool,
    /// The name of the group under About while it is being edited, and until the host has it.
    pub name: Option<Typed>,
    /// The member row whose menu is open.
    pub menu: Option<String>,
    /// The group the delete question asks about.
    pub delete: Option<String>,
    pub archived_open: bool,
    /// Unsaved words stay with their group while the user looks elsewhere.
    briefs: BTreeMap<String, Typed>,
    /// Takes a key press that lands after its field closed.
    pub scratch: TextEdit,
    /// The ways back that notices on screen offer.
    pub(super) undos: Vec<super::group_undo::Undo>,
    pub(super) pressed: super::group_undo::Pressed,
    /// Changes the host has not taken yet, by group. `sending` is on the wire and `waiting`
    /// goes after it, so quick presses never send a group without the press before.
    sending: Vec<(String, Change)>,
    pub(super) waiting: Vec<(String, Change)>,
    /// A group another device changed first, and the revision this device's edit was made over.
    /// Its changes wait until the newer group is here.
    behind: Option<(String, i64)>,
    /// Groups whose delete the host has not answered. The host adds a group it is sent and does
    /// not have, so a change after the delete would bring one back.
    deleting: BTreeSet<String>,
    /// What each command sent and its id, until the host answers it.
    pub(super) unanswered: Vec<(GroupCall, Value, String)>,
    /// The host refused a change from this device.
    pub(super) view_only: bool,
}

impl GroupsUi {
    /// The link was replaced. Commands in flight settle as `closed`.
    pub fn relink(&mut self) {
        self.view_only = false;
    }

    /// A new group, a name or words are half typed, or a change waits for the one on the wire.
    pub fn unsaved(&self) -> bool {
        self.draft.is_some()
            || self.name.is_some()
            || self.briefs.values().any(Typed::dirty)
            || !self.waiting.is_empty()
    }

    pub fn brief(&self, group: &str) -> Option<&Typed> {
        self.briefs.get(group)
    }

    pub fn saving_brief(&self, group: &str) -> bool {
        self.pending().any(|(id, change)| id == group && matches!(change, Change::Brief(_)))
    }

    pub fn saving_name(&self, group: &str) -> bool {
        self.pending().any(|(id, change)| id == group && matches!(change, Change::Name(_)))
    }

    fn pending(&self) -> impl Iterator<Item = &(String, Change)> {
        self.sending.iter().chain(&self.waiting)
    }
}

pub(super) fn name_ok(name: &str) -> bool {
    (1..=MAX_NAME_CHARS).contains(&name.trim().chars().count())
}

fn words(error: &WsError) -> String {
    match error.code.as_str() {
        CLOSED => NOT_ANSWERED.to_owned(),
        "APPROVE_NOT_ALLOWED" => CANNOT_ALLOW.to_owned(),
        "forbidden" => CANNOT_CHANGE.to_owned(),
        _ if error.message.is_empty() => "It wasn't saved. Try again.".to_owned(),
        _ => error.message.clone(),
    }
}

impl State {
    /// Why this device cannot change groups, if it cannot.
    pub(crate) fn groups_locked(&self) -> Option<String> {
        self.crew.hire_blocked().or_else(|| {
            let watching = self.crew_ui.groups.view_only
                || self.device_trust.list.current_device_access == Some(DeviceAccess::ViewOnly);
            watching.then(|| CANNOT_CHANGE.to_owned())
        })
    }

    /// Why New group is off, if it is.
    pub(crate) fn new_group_blocked(&self) -> Option<String> {
        self.groups_locked().or_else(|| (self.crew.members.len() < NEW_GROUP_MEMBERS).then(|| TOO_FEW.to_owned()))
    }

    /// Whether to offer what an older host does not know: approvals and Archive.
    pub(crate) fn group_approvals_offered(&self) -> bool {
        host_knows_approvals(&self.crew.groups) != Some(false)
    }

    /// Whether everybody in a group can answer by themselves: an older host has only the lead do so.
    pub(crate) fn group_answers_offered(&self) -> bool {
        host_knows_answers(&self.crew.groups) != Some(false)
    }

    /// Who answers in the group that is being made.
    pub(super) fn new_group_answers(&self, draft: &Draft) -> Answers {
        match draft.answers {
            Answers::Everyone if !self.group_answers_offered() => Answers::Lead,
            answers => answers,
        }
    }

    /// The group as the user left it, before the host has answered.
    pub(crate) fn shown_group(&self, id: &str) -> Option<CrewGroupView> {
        let mut group = self.crew.groups.iter().find(|group| group.id == id)?.clone();
        for (_, change) in self.crew_ui.groups.pending().filter(|(of, _)| of == id) {
            group.apply(change);
        }
        Some(group)
    }

    /// The group whose page is open.
    pub(crate) fn open_group(&self) -> Option<CrewGroupView> {
        match &self.crew.crew_page {
            CrewPage::Group { id } => self.shown_group(id),
            _ => None,
        }
    }

    pub(crate) fn new_group(&mut self) {
        if self.new_group_blocked().is_none() {
            self.close_drawer_raw();
            self.crew_ui.groups.draft = Some(Draft::new());
        }
    }

    /// Close the form. A save on the wire still lands.
    pub(crate) fn close_new_group(&mut self) {
        super::keep_draft::closed(self);
        self.crew_ui.groups.draft = None;
        self.close(NEW_ANSWERS);
        self.close(NEW_LEAD);
        self.close(NEW_HOPS);
    }

    pub(crate) fn crew_create_group(&mut self) {
        if self.groups_locked().is_some() {
            return;
        }
        let (approvals, answers) = (self.group_approvals_offered(), self.group_answers_offered());
        let Some(draft) = &mut self.crew_ui.groups.draft else { return };
        if draft.saving {
            return;
        }
        if let Some(missing) = draft.missing() {
            draft.error = Some(missing.to_owned());
            return;
        }
        let name = draft.name.text.trim().to_owned();
        let id = draft.id.clone().unwrap_or_else(|| group_id(&name, &self.crew.groups));
        let mut group = CrewGroupView::new(id.clone(), name, draft.picked.clone());
        group.lead = draft.lead().cloned();
        if answers {
            // Said in either case: a group without the setting is one that everybody answers in.
            group.apply(&Change::Answers(Answers::Everyone));
            group.apply(&Change::Answers(draft.answers));
        }
        group.hop_cap = draft.hops;
        if approvals {
            group.apply(&Change::JustDoIt(draft.just_do_it));
        }
        draft.id = Some(id.clone());
        draft.saving = true;
        draft.error = None;
        self.send_group(UPSERT, json!({ "group": group }), GroupCall::Create(id));
    }

    pub(crate) fn group_deleting(&self, id: &str) -> bool {
        self.crew_ui.groups.deleting.contains(id)
    }

    /// Change one thing about a group.
    pub(crate) fn change_group(&mut self, id: &str, change: Change) {
        if self.groups_locked().is_some() || self.group_deleting(id) {
            return;
        }
        self.crew_ui.groups.waiting.push((id.to_owned(), change));
        self.send_group_changes();
    }

    /// Send every waiting change of one group as one save, once the last save is answered. A
    /// change another device was quicker than goes out over the group as it is now.
    fn send_group_changes(&mut self) {
        while self.crew_ui.groups.sending.is_empty() {
            let stored = |id: &String| self.crew.groups.iter().find(|group| group.id == *id);
            let ui = &mut self.crew_ui.groups;
            let newer = ui.behind.take_if(|(id, over)| stored(id).and_then(CrewGroupView::revision) != Some(*over));
            let held = |id: &String| ui.behind.as_ref().is_some_and(|(behind, _)| behind == id);
            let Some((id, _)) = ui.waiting.iter().find(|(id, _)| !held(id)).cloned() else { return };
            let (mut now, later): (Vec<_>, _) = std::mem::take(&mut ui.waiting).into_iter().partition(|(of, _)| *of == id);
            ui.waiting = later;
            let Some(stored) = stored(&id) else { continue };
            // Words typed over someone else's go out only once the user has seen those: the field
            // says so, and Save sends them again.
            let elsewhere = ui.briefs.get(&id).is_some_and(|brief| brief.changed_elsewhere(&stored.brief));
            if elsewhere && newer.is_some_and(|(behind, _)| behind == id) {
                now.retain(|(_, change)| !matches!(change, Change::Brief(_)));
            }
            let mut group = stored.clone();
            for (_, change) in &now {
                group.apply(change);
            }
            if group != *stored {
                let mut payload = json!({ "group": group });
                if let Some(revision) = stored.revision() {
                    payload["baseRevision"] = json!(revision);
                }
                self.crew_ui.groups.sending = now;
                self.send_group(UPSERT, payload, GroupCall::Change);
            }
        }
    }

    pub(crate) fn delete_group(&mut self) {
        let Some(id) = self.crew_ui.groups.delete.take() else { return };
        if self.groups_locked().is_some() || self.group_deleting(&id) {
            return;
        }
        let ui = &mut self.crew_ui.groups;
        ui.waiting.retain(|(of, _)| *of != id);
        ui.deleting.insert(id.clone());
        self.send_group(DELETE, json!({ "groupId": id }), GroupCall::Delete(id));
    }

    /// Send one command. The very same command again, while it was never answered, reuses its id.
    fn send_group(&mut self, kind: &'static str, payload: Value, call: GroupCall) {
        let unanswered = &mut self.crew_ui.groups.unanswered;
        let last = unanswered.iter().position(|(sent, ..)| *sent == call).map(|at| unanswered.remove(at));
        let command = last.filter(|(_, same, _)| *same == payload).map_or_else(crate::ids::uuid, |(.., id)| id);
        unanswered.push((call.clone(), payload.clone(), command.clone()));
        log::info!("[crew.groups] sending {kind}");
        self.raw_call_with_command_id(kind, payload, command, |_| Pending::Crew(Call::Group(call)));
    }

    pub(crate) fn crew_group_reply(&mut self, call: GroupCall, result: Result<Option<Value>, WsError>) {
        let closed = matches!(&result, Err(e) if e.code == CLOSED);
        let conflict = matches!(&result, Err(e) if e.code == CONFLICT);
        let ui = &mut self.crew_ui.groups;
        let sent = ui.unanswered.iter().find(|(sent, ..)| *sent == call);
        let over = sent.and_then(|(_, payload, _)| payload["baseRevision"].as_i64()).filter(|_| conflict);
        if !closed {
            ui.unanswered.retain(|(sent, ..)| *sent != call);
        }
        let mut of = None;
        if call == GroupCall::Change {
            let mut sent = std::mem::take(&mut ui.sending);
            of = sent.first().map(|(id, _)| id.clone());
            if let (Some(over), Some(id)) = (over, of.clone()) {
                log::info!("[crew.groups] another device changed the group first; the edit goes over the newer one");
                sent.append(&mut ui.waiting);
                ui.waiting = sent;
                ui.behind = Some((id, over));
                self.send_group_changes();
                return;
            }
        }
        if let GroupCall::Delete(id) = &call {
            ui.deleting.remove(id);
            of = Some(id.clone());
        }
        match result {
            Ok(view) => {
                log::info!("[crew.groups] saved");
                if call == GroupCall::Change {
                    self.group_undos_answered();
                }
                if let Some(view) = view {
                    self.crew_watched(view);
                }
                if let GroupCall::Create(id) = call
                    && self.crew_ui.groups.draft.as_ref().is_some_and(|draft| draft.id.as_ref() == Some(&id))
                {
                    self.group_created(id);
                }
            }
            Err(e) => {
                log::warn!("[crew.groups] refused: {}", e.code);
                ui.view_only |= e.code == "forbidden";
                self.group_refused(&call, of.as_deref(), &e);
            }
        }
        self.send_group_changes();
    }

    /// Say why a command failed: in the form it came from, or as a notice. `of` is the group that
    /// was changed or deleted.
    fn group_refused(&mut self, call: &GroupCall, of: Option<&str>, error: &WsError) {
        let ui = &mut self.crew_ui.groups;
        // What was pressed after it on this group was built on a change that did not land. What
        // waits for another group still goes.
        if *call == GroupCall::Change {
            ui.waiting.retain(|(id, _)| Some(id.as_str()) != of);
            ui.behind.take_if(|(id, _)| Some(id.as_str()) == of);
        }
        if let GroupCall::Create(id) = call
            && let Some(draft) = ui.draft.as_mut().filter(|draft| draft.id.as_ref() == Some(id))
        {
            draft.saving = false;
            draft.error = Some(words(error));
            if error.code != CLOSED {
                draft.id = None;
            }
            return;
        }
        let name = of.and_then(|id| self.group_named(id)).map_or("the group", |group| group.name.as_str());
        let title = match call {
            GroupCall::Create(_) => "Could not create the group".to_owned(),
            GroupCall::Change => format!("Could not change {name}"),
            GroupCall::Delete(_) => format!("Could not delete {name}"),
        };
        self.drop_stale_group_undos();
        self.toast_error(&title, &words(error));
        if *call == GroupCall::Change {
            if error.code == CLOSED {
                self.group_undos_lost();
            } else {
                self.group_undos_answered();
            }
        }
    }

    fn group_created(&mut self, id: String) {
        self.close_new_group();
        self.open_group_here(&id);
    }

    /// A Crew frame arrived. What is being typed stays; what is gone closes.
    pub(crate) fn crew_groups_watched(&mut self) {
        let (groups, members) = (&self.crew.groups, &self.crew.members);
        let ui = &mut self.crew_ui.groups;
        ui.briefs.retain(|id, _| groups.iter().any(|group| group.id == *id));
        for group in groups {
            if let Some(brief) = ui.briefs.get_mut(&group.id) {
                brief.follow(&group.brief);
            }
        }
        // The group has the new name, whether or not the answer came.
        let about = ui.about.as_ref().and_then(|id| groups.iter().find(|group| group.id == *id));
        let named = |name: &Typed| name.dirty() && about.is_some_and(|group| group.name == name.edit.text.trim());
        if ui.name.as_ref().is_some_and(named) {
            ui.name = None;
        }
        let gone = |id: &String| !groups.iter().any(|group| group.id == *id);
        // The crew shows that these were done, whether or not their answer came.
        ui.unanswered.retain(|(sent, ..)| match sent {
            GroupCall::Create(id) => gone(id),
            GroupCall::Delete(id) => !gone(id),
            GroupCall::Change => true,
        });
        if ui.delete.as_ref().is_some_and(gone) {
            ui.delete = None;
        }
        // The save that lost its answer had landed.
        let landed = ui.draft.as_ref().filter(|draft| !draft.saving).and_then(|draft| draft.id.clone());
        let landed = landed.filter(|id| !gone(id));
        if let Some(draft) = &mut ui.draft {
            draft.picked.retain(|id| members.iter().any(|m| m.id == *id));
        }
        if let Some(id) = landed {
            self.group_created(id);
        }
        if !self.any_archived() {
            self.crew_ui.groups.archived_open = false;
        }
        self.leave_gone_group();
        self.send_group_changes();
        self.drop_stale_group_undos();
        self.offer_lost_group_undos();
    }

    /// Every group surface over the page: the form, the archived list, the delete question, then
    /// the menus.
    pub(super) fn group_layer(&self, t: &'static theme::Tokens, phone: Option<(f32, f32)>, layer: &mut Vec<rune::El>) {
        let mut menus = Vec::new();
        super::group_rail::archived(self, t, phone, layer);
        super::group_new::build(self, t, phone, layer, &mut menus);
        super::group_settings::delete_dialog(self, t, phone.is_some(), layer);
        layer.extend(menus);
    }

    /// The open group was deleted, here or on another device.
    pub(crate) fn leave_gone_group(&mut self) {
        self.close_gone_group_tabs();
        let CrewPage::Group { id } = &self.crew.crew_page else { return };
        let gone = self.crew.loaded && !self.crew.groups.iter().any(|group| group.id == *id);
        if gone && self.crew.mode == WorkspaceMode::Crew {
            log::info!("[crew.groups] the open group is gone");
            self.show_crew_page(CrewPage::Today);
        }
    }

    pub(crate) fn open_group_about(&mut self, id: &str) {
        let Some(group) = self.crew.groups.iter().find(|group| group.id == id) else { return };
        let ui = &mut self.crew_ui.groups;
        ui.briefs.entry(group.id.clone()).or_insert_with(|| Typed::of(&group.brief));
        if ui.about.as_deref().is_some_and(|open| open != id) {
            self.close_group_about();
        }
        self.crew_ui.groups.about = Some(id.to_owned());
    }

    /// Close About and everything open on it. Unsaved words stay.
    pub(crate) fn close_group_about(&mut self) {
        let ui = &mut self.crew_ui.groups;
        ui.about = None;
        ui.name = None;
        ui.menu = None;
        ui.delete = None;
        ui.why = false;
        self.crew_ui.rooms.work = None;
        for menu in [ANSWERS, LEAD, HOPS, ADD, MENU].into_iter().chain(super::group_parts::PICK_AI) {
            self.close(menu);
        }
    }

    /// The way back on a group's settings, to its conversation.
    pub(super) fn leave_group_about(&mut self) {
        self.crew_address.up = true;
        self.close_group_about();
    }

    /// Show or hide "About this group" beside the conversation. It stays so on this device.
    pub(crate) fn show_group_panel(&mut self, open: bool) {
        self.close(ANSWERS);
        self.close(LEAD);
        self.close(ADD);
        self.crew.group_panel_closed = !open;
        self.persist_crew();
    }

    /// Open the Brain tab of a teammate, where their AI is picked, in the workspace on screen.
    pub(crate) fn pick_another_ai(&mut self, id: &str) {
        self.close_group_about();
        self.open_about_here(id);
        self.select_about_tab(super::about_state::AboutTab::Brain);
    }

    /// "Check again", on a computer whose Troupe did not know groups: ask it for this one anew.
    pub(crate) fn check_groups_again(&mut self, id: &str) {
        self.crew_ui.rooms.unsupported = false;
        self.reload_room(id);
    }

    pub(crate) fn rename_group(&mut self, id: &str) {
        let Some(group) = self.shown_group(id) else { return };
        let mut name = Typed::of(&group.name);
        name.edit.focused = true;
        self.crew_ui.groups.name = Some(name);
    }

    /// Save the name in the field. It stays there until the host has it, so a lost link loses
    /// nothing.
    pub(crate) fn save_group_name(&mut self, id: &str) {
        let Some(name) = self.crew_ui.groups.name.as_ref().map(|name| name.edit.text.trim().to_owned()) else { return };
        if !name_ok(&name) || self.crew_ui.groups.saving_name(id) {
            return;
        }
        if self.shown_group(id).is_some_and(|group| group.name == name) {
            self.crew_ui.groups.name = None;
        } else {
            self.change_group(id, Change::Name(name));
        }
    }

    pub(crate) fn save_group_brief(&mut self, id: &str) {
        let Some(brief) = self.crew_ui.groups.briefs.get(id).filter(|brief| brief.dirty()) else { return };
        let brief = Change::Brief(brief.edit.text.trim().to_owned());
        self.change_group(id, brief);
    }

    /// Give up the typing for what another device saved.
    pub(crate) fn use_saved_group_brief(&mut self, id: &str) {
        if let Some(group) = self.crew.groups.iter().find(|group| group.id == id) {
            self.crew_ui.groups.briefs.insert(group.id.clone(), Typed::of(&group.brief));
        }
    }

    pub(crate) fn clip_group_brief(&mut self, id: &str) {
        if let Some(brief) = self.crew_ui.groups.briefs.get_mut(id) {
            brief.clip();
        }
    }

    /// The brief field's text, or a spare one when the group closed under a key press.
    pub(crate) fn group_brief_edit(&mut self, id: &str) -> &mut TextEdit {
        let ui = &mut self.crew_ui.groups;
        match ui.briefs.get_mut(id) {
            Some(brief) => &mut brief.edit,
            None => &mut ui.scratch,
        }
    }

    /// Archive a group and leave its page, or bring one back.
    pub(crate) fn archive_group(&mut self, id: &str, archived: bool) {
        if self.groups_locked().is_some() || self.group_deleting(id) {
            return;
        }
        self.change_group(id, Change::Archived(archived));
        if archived {
            self.say_group_archived(id);
            match self.crew.mode {
                WorkspaceMode::Crew => self.open_crew_page(CrewPage::Today),
                WorkspaceMode::Code => self.leave_code_group(id),
            }
        } else if !self.any_archived() {
            self.crew_ui.groups.archived_open = false;
        }
    }

    pub(crate) fn any_archived(&self) -> bool {
        self.crew.groups.iter().any(|group| self.shown_group(&group.id).is_some_and(|group| group.archived))
    }
}
